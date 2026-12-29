// Starts the real app against the test service and talks to its web view.
//
// Environment: SLUICE_BIN   folder with the built programs (feature "dev")
//              SLUICE_WORK  folder for the test data and programs
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync } from "node:fs";
import { lookup } from "node:dns/promises";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright-core";

export { sleep };
export const BIN = process.env.SLUICE_BIN ?? fail("SLUICE_BIN is not set");
export const WORK = process.env.SLUICE_WORK ?? fail("SLUICE_WORK is not set");
export const PROGRAMS = join(WORK, "programs");
export const PIPE = "\\\\.\\pipe\\sluice-dev";
const PORT = 9333;

function fail(message) {
  throw new Error(message);
}

/** The only programs that these tests ever block. */
export function preparePrograms(names = ["probe-a.exe", "probe-b.exe", "probe-c.exe", "curl.exe"]) {
  mkdirSync(PROGRAMS, { recursive: true });
  for (const name of names) {
    const to = join(PROGRAMS, name);
    if (!existsSync(to)) copyFileSync(name === "curl.exe" ? "C:\\Windows\\System32\\curl.exe" : join(BIN, "sluice-probe.exe"), to);
  }
}

export async function example(family = 4) {
  return (await lookup("example.com", { family })).address;
}

/** Process id behind the window that has the keyboard, as Windows sees it. */
export function foregroundPid() {
  const script = `Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);'; $p=0; [void][W.U]::GetWindowThreadProcessId([W.U]::GetForegroundWindow(), [ref]$p); $p`;
  return Number(spawnSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" }).stdout.trim());
}

/** Lets a test program connect. Returns whether it could. */
export async function connect(name, port = 443, family = 4) {
  const ip = await example(family);
  const to = family === 6 ? `[${ip}]:${port}` : `${ip}:${port}`;
  const args = name === "curl.exe" ? ["-s", "-o", "NUL", "-m", "4", `https://example.com:${port}`] : ["connect", to];
  return new Promise((done) => spawn(join(PROGRAMS, name), args, { stdio: "ignore" }).on("exit", (code) => done(code === 0)));
}

export function cli(...args) {
  const r = spawnSync(join(BIN, "sluice.exe"), [...args, "--json"], { env: { ...process.env, SLUICE_DEV_PIPE: PIPE }, encoding: "utf8", timeout: 10_000 });
  let value = null;
  try {
    value = JSON.parse(r.stdout);
  } catch {
    // Not every command prints something.
  }
  return { code: r.status, value };
}

export async function until(what, test, ms = 8000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > end) throw new Error(`Did not happen in time: ${what}`);
    await sleep(100);
  }
}

export const serviceIsUp = (ms = 15_000) => until("the test service answers", () => cli("status").code === 0, ms);

/** Tests of other parts begin after the first setup. */
export function skipSetup() {
  if (cli("status").value.setup_done) return;
  const request = JSON.stringify({ cmd: "finish_setup", args: { setup: null } });
  cli("approve", Buffer.from(request).toString("hex"));
}

const started = [];

/** Ends the apps that this run started, and no others. */
export function stopAll() {
  for (const child of started.splice(0)) child.kill();
}

/** Starts the app and returns helpers for its windows. */
export async function startApp(args = []) {
  const child = spawn(join(BIN, "sluice-app.exe"), args, {
    stdio: "inherit",
    env: {
      ...process.env,
      SLUICE_DEV_PIPE: PIPE,
      SLUICE_DEV_DATA: join(WORK, "web"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    },
  });
  started.push(child);
  let browser = null;
  const windows = async () => {
    // The web view ends with its last window, and with it this connection.
    if (!browser?.isConnected()) browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`).catch(() => null);
    return browser?.contexts().flatMap((c) => c.pages()) ?? [];
  };
  const window = (name, ms = 15_000) =>
    until(`the ${name} window opens`, async () => (await windows()).find((p) => p.url().includes("tauri") && p.url().endsWith("#popup") === (name === "popup")), ms);
  const errors = [];
  return {
    child,
    windows,
    errors,
    async main() {
      const page = await window("main");
      page.on("pageerror", (e) => errors.push(String(e)));
      page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
      await page.waitForSelector("header");
      return page;
    },
    popup: (ms) => window("popup", ms),
    async stop() {
      await browser?.close().catch(() => {});
      child.kill();
      await sleep(300);
    },
  };
}
