import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Profiler } from "react";
import { beforeEach, expect, test } from "vitest";
import { App } from "./App";
import { clearMessage } from "./lib/messages";
import { setPrefs } from "./lib/prefs";
import { followService } from "./lib/service";
import { Popup } from "./pages/Popup";
import { program, reset, service, tell } from "./test-service";

followService();

beforeEach(() => {
  reset();
  clearMessage();
  setPrefs({ filters: { page: "programs" }, sort: {} });
});

async function show() {
  const user = userEvent.setup();
  render(<App />);
  act(tell);
  await screen.findByTitle("Change the mode");
  await waitFor(() => {
    expect(screen.getByTitle("Change the mode")).toHaveProperty("disabled", false);
  });
  return user;
}

test("the window comes to rest after a change", async () => {
  service.programs = [program(1)];
  let renders = 0;
  const seen = () => {
    // Throwing here ends a loop that would otherwise never let go.
    if (++renders > 200) throw new Error("The window renders without end.");
  };
  render(
    <Profiler id="app" onRender={seen}>
      <App />
    </Profiler>,
  );
  act(tell);
  await screen.findByText("Program 1");
  await new Promise((done) => setTimeout(done, 100));
  const before = renders;
  await new Promise((done) => setTimeout(done, 200));
  expect(renders).toBe(before);
});

const names = () => screen.getAllByRole("row").slice(1).map((r) => within(r).getAllByRole("gridcell")[0]?.textContent);

test("an empty list says what will appear", async () => {
  await show();
  expect(await screen.findByText("Programs appear here as soon as they use the network.")).toBeVisible();
});

test("a program is blocked from the keyboard alone, and can be undone", async () => {
  service.programs = [program(1), program(2)];
  const user = await show();
  const list = await screen.findByRole("grid", { name: "Programs" });
  await screen.findByText("Program 1");
  list.focus();
  await user.keyboard("{ArrowDown}{Control>}b{/Control}");
  await waitFor(() => {
    expect(service.changes).toEqual([{ cmd: "set_access", args: { programs: [2], direction: null, action: "block", lifetime: { kind: "always" } } }]);
  });
  await user.click(await screen.findByRole("button", { name: "Undo" }));
  expect(service.changes[1]).toEqual({ cmd: "undo", args: {} });
});

test("shift selects a range, and actions name the number", async () => {
  service.programs = [program(1), program(2), program(3)];
  const user = await show();
  await user.click(await screen.findByText("Program 1"));
  await user.keyboard("{Shift>}");
  await user.click(screen.getByText("Program 3"));
  await user.keyboard("{/Shift}");
  await user.pointer({ keys: "[MouseRight]", target: screen.getByText("Program 2") });
  await user.click(await screen.findByRole("menuitem", { name: /Block 3 programs/ }));
  expect(service.changes[0]).toMatchObject({ args: { programs: [1, 2, 3] } });
});

test("actions that do not apply are left out", async () => {
  service.programs = [program(1, { essential: true, name: "Windows part" })];
  const user = await show();
  await user.pointer({ keys: "[MouseRight]", target: await screen.findByText("Windows part") });
  const menu = await screen.findByRole("menu");
  expect(within(menu).queryByText(/Block/)).toBeNull();
  expect(within(menu).getByText("Copy path")).toBeVisible();
});

test("rows keep their places while the user reads", async () => {
  service.programs = [program(1, { last_seen: 100 }), program(2, { last_seen: 90 })];
  await show();
  await screen.findByText("Program 1");
  const list = screen.getByRole("grid", { name: "Programs" });
  fireEvent.pointerEnter(list);
  service.programs = [program(1, { last_seen: 100 }), program(2, { last_seen: 200 }), program(3, { last_seen: 300 })];
  act(tell);
  const button = await screen.findByRole("button", { name: "Show 1 new row" });
  expect(names()).toEqual(["Program 1", "Program 2"]);
  fireEvent.click(button);
  await waitFor(() => {
    expect(names()).toEqual(["Program 3", "Program 2", "Program 1"]);
  });
});

test("a change that needs an administrator is asked for again with approval", async () => {
  service.needsAdmin = true;
  const user = await show();
  await user.click(screen.getByTitle("Change the mode"));
  await user.click(await screen.findByRole("menuitemradio", { name: /Off/ }));
  await waitFor(() => {
    expect(service.commands).toContainEqual({ command: "approve", args: { request: { cmd: "allow_everything", args: {} } } });
  });
});

test("the palette finds and runs a command", async () => {
  const user = await show();
  await user.keyboard("{Control>}{Shift>}P{/Shift}{/Control}");
  await user.type(await screen.findByRole("combobox"), "go rules");
  await user.keyboard("{Enter}");
  expect(await screen.findByText("Rules appear here when you allow or block a program.")).toBeVisible();
});

test("a stopped service is shown with a button that starts it", async () => {
  const user = await show();
  service.status = null;
  act(tell);
  expect(await screen.findByText(/so all programs can connect/)).toBeVisible();
  expect(screen.getByTitle("Change the mode")).toHaveTextContent("Protection is off");
  await user.click(screen.getByRole("button", { name: "Start service" }));
  expect(service.commands.some((c) => c.command === "restart_service")).toBe(true);
});

test("the rule form explains mistakes and keeps what was typed", async () => {
  const user = await show();
  await user.keyboard("{Control>}n{/Control}");
  const dialog = await screen.findByRole("dialog");
  await user.click(within(dialog).getByRole("button", { name: "Add rule" }));
  expect(await within(dialog).findByRole("alert")).toHaveTextContent("Choose at least one program");
  await user.click(within(dialog).getByRole("radio", { name: "Every program" }));
  await user.click(within(dialog).getByRole("radio", { name: "Outgoing" }));
  await user.click(within(dialog).getByRole("radio", { name: "Chosen addresses" }));
  await user.type(within(dialog).getByLabelText("Addresses"), "example.com");
  await user.click(within(dialog).getByRole("button", { name: "Add rule" }));
  expect(await within(dialog).findByRole("alert")).toHaveTextContent("is not an address");
  await user.clear(within(dialog).getByLabelText("Addresses"));
  await user.type(within(dialog).getByLabelText("Addresses"), "10.0.0.0/8, 1.2.3.4");
  await user.click(within(dialog).getByRole("button", { name: "Add rule" }));
  await waitFor(() => {
    expect(service.changes[0]).toMatchObject({ cmd: "save_rules", args: { rules: [{ action: "block", program: null, remote: "10.0.0.0/8, 1.2.3.4", direction: "out" }] } });
  });
});

test("an ordinary user sees rules but no way to change them", async () => {
  service.programs = [program(1)];
  if (service.status) service.status.may_edit = false;
  const user = await show();
  await user.click(await screen.findByText("Program 1"));
  expect(await screen.findByText(/Only administrators of this PC can change rules/)).toBeVisible();
  screen.getAllByRole("radio", { name: "Block" }).forEach((r) => {
    expect(r).toBeDisabled();
  });
});

const attempt = { direction: "out" as const, remote: "1.2.3.4", port: 443, protocol: 6, count: 1 };
const waiting = (id: number) => ({ program: id, name: `New ${id}`, path: `C:\\n${id}.exe`, signature: { kind: "unsigned" as const }, signer_before: null, parent: "explorer.exe", since: 1, attempts: [attempt], total: 1 });

test("the popup puts the safe answer first and closing it changes nothing", async () => {
  service.waiting = [waiting(1)];
  const user = userEvent.setup();
  render(<Popup />);
  act(tell);
  expect(await screen.findByText(/Wants to connect to 1.2.3.4:443/)).toBeVisible();
  expect(screen.getByText(/has to try again/)).toBeVisible();
  const buttons = screen.getAllByRole("button").map((b) => b.textContent || b.getAttribute("aria-label"));
  expect(buttons).toEqual(["Close and keep blocking", "Details", "Keep blocking", "Allow once", "Allow for 1 hour", "Always allow"]);
  await user.click(screen.getByRole("button", { name: "Close and keep blocking" }));
  expect(service.commands).toContainEqual({ command: "popup_close", args: { programs: [1] } });
  expect(service.changes).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Allow once" }));
  expect(service.changes).toEqual([{ cmd: "answer", args: { program: 1, answer: "allow_once" } }]);
});

test("many waiting programs become one list", async () => {
  service.waiting = [waiting(1), waiting(2), waiting(3)];
  const user = userEvent.setup();
  render(<Popup />);
  act(tell);
  await screen.findByText("3 new programs were blocked");
  expect(screen.queryByRole("button", { name: "Always allow" })).toBeNull();
  await user.click(screen.getByRole("button", { name: /New 2/ }));
  await user.click(screen.getByRole("button", { name: "Keep blocking" }));
  expect(service.changes).toEqual([{ cmd: "answer", args: { program: 2, answer: "keep_blocking" } }]);
});

const STEP = { allowed: 0, blocked: 0, sent: 0, received: 0 };

test("the overview shows speed, sums and charts, and a table of the same numbers", async () => {
  setPrefs({ filters: { page: "overview" } });
  const at = new Date().setHours(0, 0, 0, 0);
  service.speed = { step_ms: 2000, samples: Array.from({ length: 150 }, (_, i) => (i === 149 ? [1500, 2_000_000] : [0, 0])), programs: [{ program: 1, name: "Busy one", path: "C:\\b.exe", sent: 1500, received: 2_000_000 }] };
  service.summary = {
    steps: [{ ...STEP, at, allowed: 1234, blocked: 7, sent: 5000, received: 3_000_000 }],
    programs: [{ program: 1, name: "Busy one", path: "C:\\b.exe", allowed: 1234, blocked: 7, sent: 5000, received: 3_000_000 }],
    addresses: [{ remote: "1.2.3.4", host: "www.example.com", allowed: 1234, blocked: 7 }],
    new_programs: [{ program: 1, name: "Busy one", path: "C:\\b.exe", first_seen: Date.now() }],
  };
  const user = await show();
  expect((await screen.findAllByText("2.0 MB/s")).length).toBeGreaterThan(0);
  const totals = screen.getByRole("region", { name: "Totals" });
  await waitFor(() => {
    expect(totals).toHaveTextContent("Connections1,234");
  });
  expect(totals).toHaveTextContent("Blocked attempts7");
  expect(screen.getByText("www.example.com")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Show connections as a table" }));
  expect(within(screen.getByRole("table")).getAllByRole("row")[1]).toHaveTextContent(/1234\s*7$/);
});

test("a chart is read with the arrow keys, and Enter opens that hour", async () => {
  setPrefs({ filters: { page: "overview" } });
  const at = new Date().setHours(0, 0, 0, 0);
  service.summary = { steps: [{ ...STEP, at, allowed: 3 }], programs: [], addresses: [], new_programs: [] };
  const user = await show();
  const chart = await screen.findByRole("group", { name: /^Connections and blocked attempts/ });
  await waitFor(() => {
    expect(screen.getByRole("region", { name: "Totals" })).toHaveTextContent("Connections3");
  });
  chart.focus();
  await user.keyboard("{ArrowRight}");
  expect(within(chart).getByRole("status")).toHaveTextContent(/3Connected/);
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("button", { name: "Show all times" })).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Show all times" }));
  expect(screen.queryByRole("button", { name: "Show all times" })).toBeNull();
});

test("numbers of a lost service do not stay on the screen", async () => {
  setPrefs({ filters: { page: "overview" } });
  service.speed = { step_ms: 2000, samples: Array.from({ length: 150 }, () => [0, 5_000_000]), programs: [] };
  await show();
  expect((await screen.findAllByText("5.0 MB/s")).length).toBeGreaterThan(0);
  service.status = null;
  act(tell);
  await screen.findByText(/so all programs can connect/);
  expect(screen.queryByText("5.0 MB/s")).toBeNull();
});

test("a name never hides the address behind it", async () => {
  service.waiting = [{ ...waiting(1), attempts: [{ ...attempt, host: "www.example.com" }] }];
  render(<Popup />);
  act(tell);
  expect(await screen.findByText(/Wants to connect to www.example.com \(1.2.3.4:443\)/)).toBeVisible();
});

test("the app can be told to ask each time again", async () => {
  setPrefs({ filters: { page: "settings" } });
  const user = await show();
  const box = await screen.findByRole("checkbox", { name: /Ask me each time in this app too/ });
  expect(box).not.toBeChecked();
  await user.click(box);
  expect(service.changes[0]).toMatchObject({ cmd: "set_settings", args: { settings: { admin_approval: true, trust_app: false } } });
});

test("one form makes rules for several programs, with times and an exception", async () => {
  service.programs = [program(1), program(2)];
  const user = await show();
  await user.keyboard("{Control>}n{/Control}");
  const dialog = within(await screen.findByRole("dialog"));
  await user.click(dialog.getByRole("radio", { name: "Allow only this" }));
  await user.click(await dialog.findByRole("checkbox", { name: "Program 1" }));
  // Installed, but never seen on the network.
  await user.click(await dialog.findByRole("checkbox", { name: "Chat" }));
  await user.click(dialog.getByRole("radio", { name: "Local network" }));
  await user.click(dialog.getByRole("radio", { name: "Web" }));
  await user.click(dialog.getByRole("radio", { name: "Weekends" }));
  expect(dialog.getByText(/^Lets Program 1 and Chat connect in both directions with the local network on ports 80, 443, and blocks everything else. When: Sat, Sun, all day.$/)).toBeVisible();
  expect(await dialog.findByText(/of 200 connections/)).toBeVisible();
  await user.click(dialog.getByRole("button", { name: "Add rule" }));
  await waitFor(() => {
    expect(service.changes).toHaveLength(1);
  });
  const weekend = { days: 0b110_0000, from: 0, to: 1440 };
  const p1 = "C:\\Apps\\p1.exe";
  const chat = "C:\\Chat\\chat.exe";
  expect(service.changes[0]).toMatchObject({
    cmd: "save_rules",
    args: {
      rules: [
        { action: "allow", program: p1, remote: "local", port: "80, 443", schedule: weekend },
        { action: "block", program: p1, remote: null, port: null, schedule: weekend },
        { action: "allow", program: chat, remote: "local", port: "80, 443", schedule: weekend },
        { action: "block", program: chat, remote: null, port: null, schedule: weekend },
      ],
    },
  });
});

test("editing keeps what the form does not show", async () => {
  service.rules = [{ id: 7, action: "block", program: "C:\\Apps\\p1.exe", direction: "out", remote: "internet", port: "5000-6000", protocol: "udp", lifetime: { kind: "always" }, schedule: { days: 1, from: 60, to: 120 }, more_times: [{ days: 2, from: 0, to: 60 }], limit: undefined, profile: null, enabled: false, created: 5, origin: "import", name: "Games" }];
  setPrefs({ filters: { page: "rules" } });
  const user = await show();
  await user.dblClick(await screen.findByText(/Games/));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByRole("radio", { name: "Own ports" })).toBeChecked();
  expect(dialog.getByRole("radio", { name: "Own times" })).toBeChecked();
  await user.type(dialog.getByLabelText("Name, if you like"), " off");
  await user.click(dialog.getByRole("button", { name: "Save rule" }));
  await waitFor(() => {
    expect(service.changes).toHaveLength(1);
  });
  const before = JSON.parse(JSON.stringify(service.rules[0])) as object;
  expect(service.changes[0]).toEqual({ cmd: "save_rule", args: { rule: { ...before, name: "Games off" } } });
});

test("the first setup asks what to block and when, and changes nothing before its end", async () => {
  if (service.status) service.status.setup_done = false;
  service.programs = [program(1), program(2)];
  const user = userEvent.setup();
  render(<App />);
  act(tell);
  await user.click(await screen.findByRole("button", { name: "Begin" }));
  expect(screen.queryByRole("navigation")).toBeNull();
  expect(screen.getByRole("radio", { name: /Block chosen programs/ })).toBeChecked();
  const next = async () => {
    await user.click(screen.getByRole("button", { name: "Next" }));
  };
  await next();
  await user.click(await screen.findByRole("checkbox", { name: "Program 1" }));
  await user.click(screen.getByRole("checkbox", { name: "Program 2" }));
  await next();
  await user.click(screen.getByRole("radio", { name: "Nights" }));
  await user.selectOptions(screen.getByRole("combobox", { name: "Times for Program 2" }), "Always");
  await next();
  await next();
  expect(screen.getByText("Every day, 22:00 to 07:00")).toBeVisible();
  expect(service.changes).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Finish the setup" }));
  await waitFor(() => {
    expect(service.changes).toHaveLength(1);
  });
  expect(service.changes[0]).toMatchObject({
    cmd: "finish_setup",
    args: {
      setup: {
        mode: "block_chosen",
        rules: [
          { action: "block", program: "C:\\Apps\\p1.exe", schedule: { days: 127, from: 1320, to: 420 } },
          { action: "block", program: "C:\\Apps\\p2.exe", schedule: null },
        ],
        settings: { names: false, history_days: 30 },
      },
    },
  });
});

test("the setup can be skipped, and is not shown to users who may not change rules", async () => {
  if (service.status) service.status.setup_done = false;
  const user = userEvent.setup();
  const { unmount } = render(<App />);
  act(tell);
  await user.click(await screen.findByRole("button", { name: "Skip the setup" }));
  await waitFor(() => {
    expect(service.changes).toEqual([{ cmd: "finish_setup", args: { setup: null } }]);
  });
  unmount();
  if (service.status) service.status.may_edit = false;
  render(<App />);
  act(tell);
  expect(await screen.findByRole("navigation")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Skip the setup" })).toBeNull();
});

test("the chosen beginning of a rule is marked, as long as the form fits it", async () => {
  const user = await show();
  await user.keyboard("{Control>}n{/Control}");
  const dialog = within(await screen.findByRole("dialog"));
  const marked = () => within(dialog.getByRole("group", { name: "Begin with" })).getAllByRole("button", { pressed: true }).map((b) => b.textContent);
  expect(marked()).toEqual(["Block a program"]);
  for (const name of ["Keep it off the internet", "Block at certain times", "Limit its data", "Allow only some addresses", "Close a port", "Block a program"]) {
    await user.click(dialog.getByRole("button", { name }));
    expect(marked()).toEqual([name]);
  }
  // A detail changes nothing, another kind of rule does.
  await user.click(dialog.getByRole("button", { name: "Block at certain times" }));
  await user.click(dialog.getByRole("radio", { name: "Nights" }));
  expect(marked()).toEqual(["Block at certain times"]);
  await user.click(dialog.getByRole("radio", { name: "Always" }));
  expect(marked()).toEqual(["Block a program"]);
  await user.click(dialog.getByRole("radio", { name: "Allow" }));
  expect(dialog.queryAllByRole("button", { pressed: true })).toEqual([]);
});
