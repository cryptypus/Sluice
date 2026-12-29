// End-to-end test: the real app, the real service, real connections.
//   node e2e/run.mjs [main|popup|many]
// The service must be running in test mode, see scripts/test-service.ps1.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { cli, connect, foregroundPid, serviceIsUp, skipSetup, sleep, startApp, stopAll, until, WORK } from "./lib.mjs";

const axe = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
const parts = process.argv.slice(2);
let failed = 0;
function check(what, ok, detail = "") {
  if (!ok) failed++;
  console.log(`${ok ? "ok    " : "FAILED"} ${what}${detail === "" ? "" : `: ${detail}`}`);
}

const themes = ["dark", "light", "dark-contrast", "light-contrast"];
const set = (page, prefs) =>
  page.evaluate((p) => {
    localStorage.setItem("prefs", JSON.stringify({ ...JSON.parse(localStorage.getItem("prefs") ?? "{}"), ...p }));
    window.dispatchEvent(new StorageEvent("storage"));
  }, prefs);

async function accessible(page, name) {
  await page.evaluate(axe);
  const problems = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: ["wcag2a", "wcag2aa", "wcag21aa", "best-practice"] });
    return r.violations.map((v) => `${v.id} (${v.nodes.length}): ${v.nodes[0]?.html.slice(0, 120)} ${v.nodes[0]?.any[0]?.message ?? ""}`);
  });
  check(`accessible: ${name}`, problems.length === 0, problems.join("\n        "));
}

/** True if the page needs no sideways scrolling and nothing sticks out. */
const fits = (page) => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth && document.body.scrollWidth <= window.innerWidth);

/** Processor time of the app and its web view, in ms. */
function cpu(pid) {
  const script = `$all=Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId; $ids=@(${pid}); do { $n=$ids.Count; $ids=@($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object ProcessId) | Select-Object -Unique) } while ($ids.Count -gt $n); (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum`;
  return Number(spawnSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" }).stdout.trim().replace(",", "."));
}

async function main() {
  cli("mode", "block-chosen");
  cli("unset", "probe-a.exe");
  await Promise.all(["probe-a.exe", "probe-b.exe"].map((n) => connect(n)));
  await until("programs are listed", () => cli("programs").value?.some((p) => p.name === "probe-a.exe"));
  const app = await startApp();
  const page = await app.main();
  await page.setViewportSize({ width: 1080, height: 700 });
  await set(page, { theme: "dark", filters: { page: "programs" }, sort: {} });

  const row = page.getByRole("row").filter({ hasText: "probe-a.exe" });
  await row.click();
  await page.keyboard.press("Control+b");
  await until("the rule is made", () => cli("rules", "list").value?.length > 0);
  check("blocked in the app: cannot connect over IPv4", !(await connect("probe-a.exe")));
  check("blocked in the app: cannot connect over IPv6", !(await connect("probe-a.exe", 443, 6)));
  check("another program still can", await connect("probe-b.exe"));
  await row.getByText("Blocked").waitFor();
  await row.locator("svg[aria-label*='blocked in']").waitFor({ timeout: 5000 });
  check("the connection line shows the blocked minute", true);
  check("the title bar says it in words", (await page.getByTitle("Change the mode").innerText()) === "Blocking 1 program");
  await page.getByRole("button", { name: "Undo" }).click();
  await until("undo works", async () => connect("probe-a.exe"));
  check("undo gives access back", true);

  await row.click({ button: "right" });
  await page.getByRole("menu").waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("menu").waitFor({ state: "detached", timeout: 2000 });
  check("Escape closes the menu and keeps the details open", await page.getByRole("button", { name: "Close details" }).isVisible());

  await page.getByTitle("Change the mode").click();
  await page.getByRole("menuitemradio", { name: /Block everything/ }).click();
  await until("the mode changes", () => cli("status").value?.mode === "block_all");
  check("block everything: a program without a rule cannot connect", !(await connect("probe-b.exe")));
  await page.getByTitle("Change the mode").click();
  await page.getByRole("menuitemradio", { name: /Off/ }).click();
  await until("everything is allowed", () => connect("probe-b.exe"));
  check("allow everything removes the filters", cli("status").value.filters === 0);
  cli("mode", "block-chosen");

  await page.waitForTimeout(500);
  for (const theme of themes) {
    await set(page, { theme });
    await accessible(page, `Programs with details, ${theme}`);
  }
  await set(page, { theme: "dark" });
  for (const name of ["Overview", "Activity", "Rules", "Settings"]) {
    await page.getByRole("navigation").getByRole("button", { name }).click();
    await page.waitForTimeout(400);
    await accessible(page, name);
    // Zooming to 200 % leaves half the pixels in each direction.
    for (const [width, height, zoom] of [[720, 480, 100], [360, 240, 200]]) {
      await page.setViewportSize({ width, height });
      await page.waitForTimeout(200);
      check(`${name} fits into 720x480 at ${zoom} %`, await fits(page));
      await page.screenshot({ path: join(WORK, `${name}-${zoom}.png`) });
    }
    await page.setViewportSize({ width: 1080, height: 700 });
  }
  check("no errors in the app", app.errors.length === 0, app.errors.join("; "));

  await sleep(1500);
  const [before, t] = [cpu(app.child.pid), Date.now()];
  await sleep(5000);
  const used = ((cpu(app.child.pid) - before) / (Date.now() - t)) * 100;
  check("the open window is quiet", used < 5, `${used.toFixed(1)} % of one core`);
  await app.stop();
}

async function popup() {
  cli("mode", "block-chosen");
  for (const p of ["probe-a.exe", "probe-c.exe"]) cli("unset", p);
  const app = await startApp(["--tray"]);
  cli("mode", "ask");
  await connect("probe-c.exe");
  const page = await app.popup();
  await page.getByText("Wants to connect to").waitFor();
  check("only the popup opens, no main window", (await app.windows()).length === 1);
  await page.waitForTimeout(500);
  const all = page.getByRole("button", { name: "Always allow" });
  const box = await all.boundingBox();
  const height = await page.evaluate(() => window.innerHeight);
  check("all buttons are visible", box && box.y + box.height <= height, `${Math.round(box?.y + box?.height)} of ${height}`);
  const front = foregroundPid();
  check("the popup does not take the keyboard", front !== app.child.pid, `process ${front} has it, the app is ${app.child.pid}`);
  await accessible(page, "popup");
  await all.click();
  await until("the answer counts", () => connect("probe-c.exe"));
  check("always allow lets the program connect", true);
  await until("the popup closes", async () => (await app.windows()).length === 0);
  check("the popup closes after the last answer", true);

  await connect("probe-a.exe");
  const again = await app.popup();
  await again.getByRole("button", { name: "Close and keep blocking" }).click();
  await until("the popup closes", async () => (await app.windows()).length === 0);
  check("closing keeps blocking", !(await connect("probe-a.exe")));
  await sleep(1500);
  check("a closed question does not come back", (await app.windows()).length === 0);
  check("but it waits in the list", cli("waiting").value.some((w) => w.name === "probe-a.exe"));
  cli("unset", "probe-c.exe");
  cli("mode", "block-chosen");
  await app.stop();
}

async function many() {
  const app = await startApp();
  const page = await app.main();
  await page.setViewportSize({ width: 1080, height: 700 });
  await set(page, { filters: { page: "programs" }, sort: {} });
  const list = page.getByRole("grid", { name: "Programs" });
  const started = Date.now();
  await page.getByRole("row").nth(5).waitFor();
  const total = Number(await list.getAttribute("aria-rowcount")) - 1;
  check("10,000 programs are listed", total >= 10_000, `${total} rows, first ones after ${Date.now() - started} ms`);
  const dom = await page.getByRole("row").count();
  check("only the visible rows exist", dom < 80, `${dom} rows in the page`);
  // Frames while scrolling: the slowest ones decide how smooth it feels.
  const frames = await page.evaluate(async () => {
    const el = document.querySelector("[role=grid]");
    const times = [];
    let last = performance.now();
    for (let i = 0; i < 180; i++) {
      el.scrollTop += 400;
      await new Promise(requestAnimationFrame);
      const now = performance.now();
      times.push(now - last);
      last = now;
    }
    return times.sort((a, b) => a - b);
  });
  const p95 = frames[Math.floor(frames.length * 0.95)];
  check("scrolling is smooth", p95 < 34, `95 % of frames under ${p95.toFixed(1)} ms`);
  const search = page.getByRole("searchbox");
  const t = Date.now();
  await search.fill("program 9999");
  await until("the search is done", async () => (await list.getAttribute("aria-rowcount")) === "2");
  check("search is quick", Date.now() - t < 600, `${Date.now() - t} ms`);
  check("no errors in the app", app.errors.length === 0, app.errors.join("; "));
  await app.stop();
}

await serviceIsUp();
skipSetup();
for (const [name, part] of Object.entries({ main, popup, many })) {
  if (parts.length ? parts.includes(name) : name !== "many") {
    console.log(name);
    try {
      await part();
    } catch (e) {
      check(name, false, e.message.split("\n").slice(0, 4).join(" "));
      stopAll();
      await sleep(500);
    }
  }
}
console.log(`${failed} failed`);
process.exit(failed ? 1 : 0);
