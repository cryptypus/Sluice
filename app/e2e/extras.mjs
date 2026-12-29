// Tests the extras with real connections, through the command line tool.
import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { BIN, cli, connect, example, PROGRAMS, serviceIsUp, sleep, until, WORK } from "./lib.mjs";

let failed = 0;
function check(what, ok, detail = "") {
  if (!ok) failed++;
  console.log(`${ok ? "ok    " : "FAILED"} ${what}${detail === "" ? "" : `: ${detail}`}`);
}
const a = join(PROGRAMS, "probe-a.exe");
const clear = () => {
  const ids = cli("rules", "list").value?.map((r) => String(r.id)) ?? [];
  if (ids.length) cli("rules", "delete", ...ids);
};

await serviceIsUp();
cli("mode", "block-chosen");
clear();
const v4 = await example(4);
const v6 = await example(6);

// Address, port and protocol
cli("rules", "add", "block", "--program", a, "--address", `${v4}/32`, "--port", "443", "--protocol", "tcp");
check("rule for an address and port blocks it", !(await connect("probe-a.exe", 443)));
check("  another port is free", await connect("probe-a.exe", 80));
check("  the other address family is free", await connect("probe-a.exe", 443, 6));
const decide = (ip, port) => cli("simulate", a, ip, String(port)).value;
check("simulator: blocked by that rule", decide(v4, 443).allowed === false && decide(v4, 443).why.kind === "rule");
check("simulator: other port allowed", decide(v4, 80).allowed === true);
clear();

// Schedules
const now = new Date();
const time = (min) => new Date(now.getTime() + min * 60_000).toTimeString().slice(0, 5);
cli("rules", "add", "block", "--program", a, "--when", `daily ${time(-5)}-${time(30)}`);
check("schedule that is active now blocks", !(await connect("probe-a.exe")));
clear();
cli("rules", "add", "block", "--program", a, "--when", `daily ${time(60)}-${time(90)}`);
check("schedule for later does not", await connect("probe-a.exe"));
clear();

// Profiles
cli("profiles", "save", "Test");
const profile = cli("profiles", "list").value.find((p) => p.name === "Test").id;
cli("rules", "add", "block", "--program", a, "--profile", String(profile));
check("rule of a profile sleeps", await connect("probe-a.exe"));
cli("profiles", "switch", String(profile));
check("and works while the profile is active", !(await connect("probe-a.exe")));
cli("profiles", "delete", String(profile));
check("deleting the profile removes its rules", cli("rules", "list").value.length === 0 && (await connect("probe-a.exe")));

// Blocklists
const list = join(WORK, "list.txt");
writeFileSync(list, `# test\n${v4}\n${v6}\nnot an address\n`);
cli("blocklists", "import", list);
const listId = cli("blocklists", "list").value.at(-1).id;
check("blocklist blocks both families", !(await connect("probe-b.exe")) && !(await connect("probe-b.exe", 443, 6)));
cli("blocklists", "delete", String(listId));
check("and is gone after deleting it", await connect("probe-b.exe"));

// Snapshots, undo, export, import
cli("rules", "add", "block", "--program", a);
cli("snapshots", "save", "With block");
const file = join(WORK, "rules.json");
if (existsSync(file)) rmSync(file);
cli("export", file);
clear();
check("rules deleted", await connect("probe-a.exe"));
const snapshot = cli("snapshots", "list").value[0].id;
cli("snapshots", "restore", String(snapshot));
check("snapshot restored", !(await connect("probe-a.exe")));
cli("undo");
check("undo of the restore", await connect("probe-a.exe"));
cli("import", file);
check("import", !(await connect("probe-a.exe")) && JSON.parse(readFileSync(file, "utf8")).rules.length === 1);
cli("rules", "add", "allow", "--program", a);
check("rule check finds the conflict", cli("rules", "check").value.some((f) => f.kind === "conflict"));
cli("snapshots", "delete", String(snapshot));
clear();

// Data use
const sum = () => cli("usage").value.filter((u) => u.name.includes("curl")).reduce((n, u) => n + u.received, 0);
const before = sum();
await connect("curl.exe");
await until("data use is counted", () => sum() > before + 500, 5000);
check("data use grows with a download", true, `${sum() - before} bytes`);

// A replaced program: allowed and signed before, unsigned after
const target = join(PROGRAMS, "replaced.exe");
copyFileSync("C:\\Windows\\System32\\curl.exe", target);
await connect("replaced.exe", 443);
const row = () => cli("programs").value.find((p) => p.path.endsWith("replaced.exe"));
const { spawnSync } = await import("node:child_process");
spawnSync(target, ["-s", "-o", "NUL", "https://example.com"]);
await until("its signer is known", () => row()?.signature.kind === "valid");
cli("allow", String(row().id));
await sleep(2200);
copyFileSync(join(BIN, "sluice-probe.exe"), target);
await connect("replaced.exe");
await until("the change is noticed", () => row()?.outgoing === "ask", 10_000);
check("another signer: allow turns into ask", !(await connect("replaced.exe")));
check("and is listed as a change", cli("alerts").value.some((x) => x.asked_again));
clear();
const id = row()?.id;
rmSync(target);
if (id) cli("unset", String(id));

check("no rules left", cli("rules", "list").value.length === 0);
console.log(`${failed} failed`);
process.exit(failed ? 1 : 0);
