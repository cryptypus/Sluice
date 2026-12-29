// Takes screenshots of every page, to look at them.
//   node e2e/look.mjs <folder for the pictures> [part …]
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { cli, connect, PROGRAMS, serviceIsUp, skipSetup, sleep, startApp, until } from "./lib.mjs";

const [out, ...parts] = process.argv.slice(2);
const wanted = (part) => parts.length === 0 || parts.includes(part);
mkdirSync(out, { recursive: true });

await serviceIsUp();
skipSetup();
if (wanted("traffic")) {
  cli("mode", "block-chosen");
  await Promise.all(["probe-a.exe", "probe-b.exe", "probe-c.exe", "curl.exe"].map((n) => connect(n)));
  await until("the programs are listed", () => cli("block", join(PROGRAMS, "probe-a.exe")).code === 0);
  await Promise.all([connect("probe-a.exe"), connect("probe-a.exe", 443, 6)]);
}
const app = await startApp();
const page = await app.main();
const set = (prefs) =>
  page.evaluate((p) => {
    localStorage.setItem("prefs", JSON.stringify({ ...JSON.parse(localStorage.getItem("prefs") ?? "{}"), ...p }));
    window.dispatchEvent(new StorageEvent("storage"));
  }, prefs);
const shot = async (name) => {
  await sleep(250);
  await page.screenshot({ path: join(out, `${name}.png`) });
};
const size = async (width, height) => page.setViewportSize({ width, height });
const go = (name) => page.getByRole("navigation").getByRole("button", { name }).click();
const tab = (name) => page.getByRole("radio", { name, exact: true }).check({ force: true });

await size(1080, 700);
await set({ theme: "dark", density: "normal", filters: { page: "programs" } });
await sleep(800);
if (wanted("programs")) {
  await shot("programs-dark");
  await page.getByRole("gridcell", { name: "probe-a" }).first().click();
  await sleep(600);
  await shot("details-dark");
  await set({ theme: "light" });
  await shot("details-light");
  await set({ theme: "dark-contrast" });
  await shot("details-contrast");
  await set({ theme: "dark" });
  await size(720, 480);
  await shot("details-small");
  await page.keyboard.press("Escape");
  await shot("programs-small");
  await size(1080, 700);
}
if (wanted("menus")) {
  await go("Programs");
  await page.getByTitle("Change the mode").click();
  await shot("mode-menu");
  await page.keyboard.press("Escape");
  await page.getByRole("gridcell", { name: "probe-b" }).first().click({ button: "right" });
  await shot("context-menu");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Shift+P");
  await shot("palette");
  await page.keyboard.press("Escape");
}
if (wanted("activity")) {
  await go("Activity");
  await tab("Open now");
  await shot("activity-live");
  await tab("History");
  await shot("activity-history");
  await tab("Data use");
  await shot("activity-usage");
  await tab("File changes");
  await shot("activity-files");
}
if (wanted("rules")) {
  await go("Rules");
  await tab("Rules");
  await shot("rules");
  await page.getByRole("button", { name: "Add rule" }).click();
  await page.getByLabel("Only at certain times").check();
  await shot("rule-editor");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Try out a connection" }).click();
  await shot("simulator");
  await page.keyboard.press("Escape");
  for (const t of ["Profiles", "Blocklists", "Snapshots"]) {
    await tab(t);
    await shot(`rules-${t.toLowerCase()}`);
  }
}
if (wanted("settings")) {
  await go("Settings");
  await shot("settings-dark");
  await set({ theme: "light" });
  await shot("settings-light");
  await set({ theme: "dark" });
}
if (wanted("popup")) {
  await connect("probe-c.exe");
  cli("mode", "ask");
  await connect("probe-c.exe");
  const popup = await app.popup();
  await sleep(700);
  await popup.screenshot({ path: join(out, "popup-one.png") });
  await popup.getByRole("button", { name: "Details" }).click();
  await sleep(300);
  await popup.screenshot({ path: join(out, "popup-details.png") });
  await connect("probe-b.exe");
  await sleep(1500);
  await popup.screenshot({ path: join(out, "popup-list.png") });
  cli("mode", "block-chosen");
}
if (wanted("readme")) {
  // The folder of the test programs holds the name of the user. Show a short
  // one instead. Nothing else in the pictures is changed.
  const shorten = (p) =>
    p.evaluate((folder) => {
      const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      while (walk.nextNode()) walk.currentNode.nodeValue = walk.currentNode.nodeValue.replaceAll(folder, "C:\\Test programs");
    }, PROGRAMS);
  cli("mode", "block-chosen");
  cli("block", join(PROGRAMS, "probe-a.exe"));
  await Promise.all(["probe-a.exe", "probe-b.exe", "probe-c.exe", "curl.exe"].map((n) => connect(n)));
  await sleep(2500);
  await go("Programs");
  await page.getByRole("row").filter({ hasText: "probe-a.exe" }).click();
  await sleep(700);
  for (const theme of ["dark", "light"]) {
    await set({ theme });
    await sleep(300);
    await shorten(page);
    await page.screenshot({ path: join(out, `programs-${theme}.png`) });
  }
  await set({ theme: "dark" });
  await go("Activity");
  await tab("History");
  await sleep(500);
  await shorten(page);
  await page.screenshot({ path: join(out, "history.png") });
  cli("unset", join(PROGRAMS, "probe-c.exe"));
  cli("mode", "ask");
  await connect("probe-c.exe");
  const popup = await app.popup();
  await popup.getByRole("button", { name: "Always allow" }).waitFor();
  await sleep(400);
  await shorten(popup);
  await popup.screenshot({ path: join(out, "popup.png") });
  cli("mode", "block-chosen");
}
console.log("errors in the app:", app.errors);
await app.stop();
process.exit(0);
