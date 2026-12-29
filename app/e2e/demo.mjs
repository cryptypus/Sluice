// The real app and the real service, with made-up traffic and no filters. Needs
// no administrator rights. Start the service first, built with the feature "dev":
//   sluice-service console --demo --data <folder> --scope <folder> --pipe \\.\pipe\sluice-dev
//
//   node e2e/demo.mjs [folder for the pictures of the README]
import { mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { cli, serviceIsUp, sleep, startApp, stopAll, until, WORK } from "./lib.mjs";

const pictures = process.argv[2];
const axe = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const CMD = "C:\\Windows\\System32\\cmd.exe";
const CURL = "C:\\Windows\\System32\\curl.exe";
const EDGE = "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe";
let failed = 0;
function check(what, ok, detail = "") {
  if (!ok) failed++;
  console.log(`${ok ? "ok    " : "FAILED"} ${what}${detail === "" ? "" : `: ${detail}`}`);
}
const set = (page, prefs) =>
  page.evaluate((p) => {
    localStorage.setItem("prefs", JSON.stringify({ ...JSON.parse(localStorage.getItem("prefs") ?? "{}"), ...p }));
    window.dispatchEvent(new StorageEvent("storage"));
  }, prefs);
async function accessible(page, name) {
  await page.evaluate(axe);
  const problems = await page.evaluate(async () => (await window.axe.run(document, { runOnly: ["wcag2a", "wcag2aa", "wcag21aa", "best-practice"] })).violations.map((v) => `${v.id}: ${v.nodes[0]?.html.slice(0, 140)} ${v.nodes[0]?.any[0]?.message ?? ""}`));
  check(`accessible: ${name}`, problems.length === 0, problems.join("\n        "));
}
const fits = (page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth);
function cpu(pid) {
  const script = `$all=Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId; $ids=@(${pid}); do { $n=$ids.Count; $ids=@($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object ProcessId) | Select-Object -Unique) } while ($ids.Count -gt $n); (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum`;
  return Number(spawnSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" }).stdout.trim().replace(",", "."));
}

/** From the first start to a protected PC, by mouse and keyboard. */
async function setup() {
  if (cli("status").value.setup_done) return console.log("       the setup was done before, start the service with SLUICE_DEV_NEW=1 to test it");
  const app = await startApp();
  const page = await app.main();
  await page.setViewportSize({ width: 1240, height: 760 });
  await set(page, { theme: "dark", filters: {}, sort: {} });
  const shot = async (name) => {
    if (pictures) await sleep(400).then(() => page.screenshot({ path: join(pictures, `${name}.png`) }));
  };
  const small = async (name) => {
    await accessible(page, name);
    for (const [width, height, zoom] of [[720, 480, 100], [360, 240, 200]]) {
      await page.setViewportSize({ width, height });
      await sleep(150);
      check(`${name} fits into 720x480 at ${zoom} %`, await fits(page));
    }
    await page.setViewportSize({ width: 1240, height: 760 });
  };
  const next = () => page.getByRole("button", { name: "Next" }).click();
  await page.getByRole("button", { name: "Begin" }).waitFor();
  check("the first start opens the setup", (await page.getByRole("navigation").count()) === 0);
  await shot("setup-1");
  await small("Setup, welcome");
  await page.keyboard.press("Tab");
  await page.getByRole("button", { name: "Begin" }).press("Enter");
  check("block chosen programs is the default", await page.getByRole("radio", { name: /Block chosen/ }).isChecked());
  await shot("setup-2");
  await small("Setup, protection");
  await next();
  await page.getByRole("checkbox", { name: "The curl executable" }).check();
  await page.getByRole("checkbox", { name: "Remote Desktop Connection" }).check();
  await shot("setup-3");
  await small("Setup, programs");
  await next();
  await page.getByRole("radio", { name: "Nights" }).check({ force: true });
  await page.getByRole("combobox", { name: "Times for The curl executable" }).selectOption("Always");
  await shot("setup-4");
  await small("Setup, times");
  await next();
  await shot("setup-5");
  await small("Setup, options");
  await next();
  await shot("setup-6");
  await small("Setup, finish");
  check("nothing changed before the end", !cli("status").value.setup_done && cli("simulate", CURL, "192.0.2.80", "443").value.allowed);
  await page.getByRole("button", { name: "Finish the setup" }).click();
  await until("the setup is done", () => cli("status").value.setup_done);
  await page.getByRole("region", { name: "Totals" }).waitFor();
  const rules = cli("rules", "list").value;
  check("the chosen program is blocked", cli("simulate", CURL, "192.0.2.80", "443").value.allowed === false);
  check("the times are kept", rules.some((r) => r.program?.endsWith("mstsc.exe") && r.schedule?.from === 1320));
  cli("undo");
  await app.stop();
}

/** The rule builder, up to what the service makes of its rules. */
async function builder() {
  cli("mode", "block-chosen");
  const before = cli("rules", "list").value.length;
  const app = await startApp();
  const page = await app.main();
  await page.setViewportSize({ width: 1240, height: 760 });
  await set(page, { theme: "dark", filters: { page: "rules" }, sort: {} });
  await page.getByRole("button", { name: "Add rule" }).click();
  const form = page.getByRole("dialog");
  await form.getByRole("checkbox", { name: "Microsoft Edge" }).check();
  await form.getByRole("radio", { name: "Internet" }).check({ force: true });
  await form.getByRole("radio", { name: "Web" }).check({ force: true });
  await form.getByRole("radio", { name: "Working hours" }).check({ force: true });
  await form.getByRole("button", { name: "Add another time" }).click();
  await form.getByRole("checkbox", { name: /certain amount of data/ }).check();
  await until("the preview counts", async () => /of [\d,.]+ connections/.test(await form.innerText()));
  check("the preview counts real history", true, (await form.getByText(/^of [\d,.]+ connections/).innerText()));
  // It follows a moment after the last change.
  await until("the preview shows the limit", async () => (await form.innerText()).includes("Used today:"));
  check("and shows what the limit has counted", true);
  await form.locator("h3", { hasText: "What happens" }).scrollIntoViewIfNeeded();
  if (pictures) await sleep(400).then(() => page.screenshot({ path: join(pictures, "builder.png") }));
  await form.getByText("Add another time").scrollIntoViewIfNeeded();
  if (pictures) await sleep(400).then(() => page.screenshot({ path: join(pictures, "builder-when.png") }));
  await accessible(page, "Rule builder");
  await set(page, { theme: "light" });
  await accessible(page, "Rule builder, light");
  await set(page, { theme: "dark" });
  for (const [width, height, zoom] of [[720, 480, 100], [360, 240, 200]]) {
    await page.setViewportSize({ width, height });
    await sleep(150);
    check(`the rule builder fits into 720x480 at ${zoom} %`, await fits(page));
    if (pictures) await page.screenshot({ path: join(pictures, `builder-${zoom}.png`) });
  }
  await page.setViewportSize({ width: 1240, height: 760 });
  // Without the limit and the times, it works at once.
  await form.getByRole("checkbox", { name: /certain amount of data/ }).uncheck();
  await form.getByRole("radio", { name: "Always" }).check({ force: true });
  await form.getByLabel("Name, if you like").fill("No web for Edge");
  await form.getByRole("button", { name: "Add rule" }).click();
  await until("the rule is saved", () => cli("rules", "list").value.length === before + 1);
  const allowed = (ip, port) => cli("simulate", EDGE, ip, String(port)).value.allowed;
  check("it blocks the web on both families", !allowed("192.0.2.10", 443) && !allowed("2001:db8:20::8", 80));
  check("and nothing else", allowed("192.168.1.5", 443) && allowed("192.0.2.10", 22));
  await page.getByText("No web for Edge").first().waitFor();
  cli("undo");

  // An amount that is used up already blocks at once.
  cli("rules", "add", "block", "--program", EDGE, "--limit", "1MB/month");
  check("a data limit that is reached blocks", !allowed("192.168.1.5", 22));
  cli("undo");
  cli("rules", "add", "block", "--program", EDGE, "--limit", "900TB/month");
  check("one that is not reached does not", allowed("192.168.1.5", 22));
  cli("undo");
  check("no errors in the app", app.errors.length === 0, app.errors.join("; "));
  await app.stop();
}

async function main() {
  cli("mode", "block-chosen");
  const app = await startApp();
  const page = await app.main();
  const shot = async (name) => {
    if (!pictures) return;
    await sleep(500);
    await page.screenshot({ path: join(pictures, `${name}.png`) });
  };
  await page.setViewportSize({ width: 1240, height: 760 });
  await set(page, { theme: "dark", filters: { page: "overview" }, sort: {} });
  const go = (name) => page.getByRole("navigation").getByRole("button", { name }).click();
  const totals = page.getByRole("region", { name: "Totals" });

  // Overview
  await until("the sums are there", async () => /Connections[1-9]/.test((await totals.innerText()).replace(/\s/g, "")));
  const steps = cli("summary", "--days", "1").value;
  check("the service sums up", steps.programs.length > 3 && steps.addresses.some((a) => a.host?.includes("example")));
  const speed = page.getByRole("region", { name: "Right now" });
  const before = await speed.innerText();
  await until("the speed moves", async () => (await speed.innerText()) !== before);
  check("the speed on the overview is live", true);
  await shot("overview");
  await page.getByRole("radio", { name: "30 days" }).check({ force: true });
  await page.getByRole("region", { name: "Busiest hours of the week" }).scrollIntoViewIfNeeded();
  check("30 days show the hours of the week", true);
  for (const theme of ["dark", "light", "dark-contrast", "light-contrast"]) {
    await set(page, { theme });
    await sleep(150);
    await accessible(page, `Overview, ${theme}`);
  }
  await set(page, { theme: "dark" });

  // A chart leads to the history of that time
  await page.getByRole("radio", { name: "7 days" }).check({ force: true });
  await sleep(600);
  await page.getByRole("group", { name: /^Connections and blocked/ }).focus();
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Show all times" }).waitFor();
  const day = new Date();
  day.setDate(day.getDate() - 6);
  const wanted = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" }).format(day);
  await until("only that day is listed", async () => (await page.getByRole("row").nth(1).innerText()).includes(wanted));
  check("a column of the chart opens the history of that day", true, wanted);
  await page.getByRole("button", { name: "Show all times" }).click();
  await shot("history");
  await page.getByRole("searchbox").fill("office.example");
  await until("the name is found", async () => (await page.getByRole("row").nth(1).innerText()).includes("office.example.net"));
  check("the history is searched by the name of an address", true);

  // Block a program and take it back
  await go("Programs");
  const row = page.getByRole("row").filter({ hasText: "Microsoft Edge" });
  await row.click();
  await page.getByText("Data use in 30 days").waitFor();
  await shot("programs-dark");
  await set(page, { theme: "light" });
  await shot("programs-light");
  await set(page, { theme: "dark" });
  await accessible(page, "Programs with details");
  await row.click({ button: "right" });
  await page.getByRole("menu").waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("menu").waitFor({ state: "detached", timeout: 2000 });
  check("Escape closes the menu and keeps the details open", await page.getByRole("button", { name: "Close details" }).isVisible());
  await page.keyboard.press("Control+b");
  await row.getByText("Blocked").waitFor();
  check("the title of the mode counts it", (await page.getByTitle("Change the mode").innerText()) === "Blocking 3 programs");
  check("the service blocks it", cli("simulate", EDGE, "192.0.2.10", "443").value.allowed === false);
  await page.getByRole("button", { name: "Undo" }).click();
  await until("undo works", () => cli("simulate", EDGE, "192.0.2.10", "443").value.allowed === true);
  check("undo gives access back", true);

  for (const name of ["Rules", "Settings", "Activity", "Overview"]) {
    await go(name);
    await sleep(400);
    if (name === "Rules") await shot("rules");
    await accessible(page, name);
    for (const [width, height, zoom] of [[720, 480, 100], [360, 240, 200]]) {
      await page.setViewportSize({ width, height });
      await sleep(200);
      check(`${name} fits into 720x480 at ${zoom} %`, await fits(page));
    }
    await page.setViewportSize({ width: 1240, height: 760 });
    await sleep(200);
  }
  check("no errors in the app", app.errors.length === 0, app.errors.join("; "));
  const [start, t] = [cpu(app.child.pid), Date.now()];
  await sleep(6000);
  const used = ((cpu(app.child.pid) - start) / (Date.now() - t)) * 100;
  check("the live overview is easy on the processor", used < 10, `${used.toFixed(1)} % of one core`);
  await app.stop();
}

/** One approval at the installation is enough for the app, but only for the app. */
async function approval() {
  cli("mode", "block-chosen");
  cli("settings", "--admin-approval", "true");
  check("another program cannot switch protection off", cli("mode", "off").code !== 0 && cli("status").value.mode === "block_chosen");
  const app = await startApp();
  const page = await app.main();
  await set(page, { theme: "dark", filters: { page: "settings" }, sort: {} });
  await page.getByTitle("Change the mode").click();
  await page.getByRole("menuitemradio", { name: /Ask for new/ }).click();
  await until("the mode changes without a prompt", () => cli("status").value.mode === "ask");
  check("the app changes the mode without a prompt", true);
  await page.getByTitle("Change the mode").click();
  await page.getByRole("menuitemradio", { name: /Block chosen/ }).click();
  await until("the mode is back", () => cli("status").value.mode === "block_chosen");
  await accessible(page, "Settings with both approvals");
  await page.getByRole("checkbox", { name: /Other programs need/ }).click();
  await until("the setting is saved", () => cli("settings").value.admin_approval === false);
  await app.stop();
}

async function popup() {
  // Answer for all others, so that only one program asks.
  for (const p of cli("programs").value) if (p.path !== CMD) cli("allow", p.path);
  cli("unset", CMD);
  const app = await startApp(["--tray"]);
  cli("mode", "ask");
  const page = await app.popup(120_000);
  await page.getByText(/Wants to connect to/).waitFor();
  await sleep(500);
  await set(page, { theme: "dark" });
  await accessible(page, "popup");
  if (pictures) await page.screenshot({ path: join(pictures, "popup.png") });
  await page.getByRole("button", { name: "Always allow" }).click();
  await until("the popup closes", async () => (await app.windows()).length === 0);
  check("an answer closes the popup and counts", cli("simulate", CMD, "192.0.2.1", "443").value.allowed === true);
  cli("mode", "block-chosen");
  await app.stop();
}

mkdirSync(WORK, { recursive: true });
if (pictures) mkdirSync(pictures, { recursive: true });
await serviceIsUp();
if (!cli("programs").value?.some((p) => p.path.endsWith("mstsc.exe"))) throw new Error("This is not the demo service.");
for (const part of [setup, builder, main, approval, popup]) {
  try {
    await part();
  } catch (e) {
    check(part.name, false, e.message.split("\n").slice(0, 4).join(" "));
    stopAll();
    await sleep(500);
  }
}
console.log(`${failed} failed`);
process.exit(failed ? 1 : 0);
