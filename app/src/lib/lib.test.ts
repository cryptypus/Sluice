import { expect, test } from "vitest";
import { access } from "../pages/Programs";
import { between, check, checkDraft, draftOf, rulesOf, timesId, weekOf, whenText } from "./rules";
import { program } from "../test-service";
import type { Rule } from "../types/Rule";
import { ceiling, HOUR, midnight, slots, total, week } from "./charts";
import { matches, searchCommands } from "./commands";
import { csvField, historyCsv } from "./export";
import { ago, bytes, describe, describeStrip, endpoint, schedule } from "./words";

test("words", () => {
  expect(bytes(999)).toBe("999 B");
  expect(bytes(1500)).toBe("1.5 KB");
  expect(bytes(250_000_000)).toBe("250 MB");
  expect(endpoint("::1", 80)).toBe("[::1]:80");
  expect(ago(0, 5 * 60_000)).toBe("5 min ago");
  expect(schedule({ days: 127, from: 1320, to: 360 })).toBe("Every day, 22:00 to 06:00");
  expect(schedule({ days: 0b1100000, from: 0, to: 60 })).toBe("Sat, Sun, 00:00 to 01:00");
  expect(describe(null)).toBe("Protection is off");
  expect(describeStrip("")).toBe("No traffic in the last hour");
  expect(describeStrip("0123")).toBe("Last hour: connected in 2 minutes, blocked in 2 minutes");
});

test("what a program may do, in words", () => {
  expect(access(program(1), "block_chosen")).toEqual({ text: "", blocked: false });
  expect(access(program(1), "ask").text).toBe("Blocked by mode");
  expect(access(program(1, { outgoing: "block", incoming: "block" }), "block_chosen")).toEqual({ text: "Blocked", blocked: true });
  expect(access(program(1, { incoming: "block" }), "block_chosen").text).toBe("Incoming blocked");
  expect(access(program(1, { outgoing: "allow", incoming: "block" }), "ask").text).toBe("Incoming blocked");
  expect(access(program(1, { outgoing: "allow", ends: { kind: "process" } }), "ask").text).toBe("Outgoing allowed for now");
  expect(access(program(1, { essential: true }), "block_all").text).toBe("Always allowed");
});

test("exports cannot carry formulas", () => {
  expect(csvField("=cmd()")).toBe("'=cmd()");
  expect(csvField('a "b", c')).toBe('"a ""b"", c"');
  const row = { id: 1, at: 0, program: 1, name: "A,B", direction: "out" as const, remote: "1.1.1.1", port: 1, protocol: 17, allowed: false, count: 2, why: null };
  expect(historyCsv([row]).split("\r\n")[1]).toBe('1970-01-01T00:00:00.000Z,blocked,out,UDP,1.1.1.1,1,2,"A,B"');
});

test("commands are found by any of their words", () => {
  const c = ["Block program", "Go to Programs", "Show program log"].map((title) => ({ id: title, title, run: () => undefined }));
  expect(searchCommands(c, "prog blo").map((x) => x.title)).toEqual(["Block program"]);
  expect(searchCommands(c, "go").map((x) => x.title)[0]).toBe("Go to Programs");
  expect(matches({ key: "P", ctrlKey: true, shiftKey: true, altKey: false } as KeyboardEvent, "Ctrl+Shift+P")).toBe(true);
  expect(matches({ key: "p", ctrlKey: true, shiftKey: false, altKey: false } as KeyboardEvent, "Ctrl+Shift+P")).toBe(false);
});

test("mistakes in a rule", () => {
  const rule = { program: null, remote: null, port: null, protocol: null, schedule: null } as Rule;
  expect(check(rule)).toMatch(/Choose a program/);
  for (const remote of ["1.2.3.4", "10.0.0.0/8", "10.0.0.1-10.0.0.9", "2001:db8::/32", "::1"]) expect(check({ ...rule, remote })).toBeNull();
  for (const remote of ["example.com", "1.2.3", "1.2.3.4/x", "a-b-c"]) expect(check({ ...rule, remote })).toMatch(/is not an address/);
  for (const port of ["0", "70000", "9-1", "x"]) expect(check({ ...rule, port })).toMatch(/A port is/);
  expect(check({ ...rule, port: "6000-7000" })).toBeNull();
});

test("charts cut time into hours and days", () => {
  const now = new Date(2026, 5, 17, 15, 30).getTime();
  const step = (at: number) => ({ at, allowed: 1, blocked: 2, sent: 3, received: 4 });
  const today = slots([step(midnight(0, now)), step(midnight(0, now) + 15 * HOUR), step(midnight(1, now))], "1", now);
  expect(today).toHaveLength(24);
  expect(total(today, "allowed")).toBe(2);
  expect(today[15]).toMatchObject({ blocked: 2, received: 4 });
  const days = slots([step(midnight(6, now)), step(midnight(0, now) - 1), step(now)], "7", now);
  expect(days.map((d) => d.allowed)).toEqual([1, 0, 0, 0, 0, 1, 1]);
  expect(slots([], "30", now)).toHaveLength(30);
  // Every day begins where the one before ends, also when the clock changes.
  const year = Array.from({ length: 366 }, (_, i) => midnight(i, now));
  expect(year.every((m) => new Date(m).getHours() === 0)).toBe(true);
  // 17 June 2026 is a Wednesday.
  expect(week([step(now)])[2]?.[15]).toBe(3);
});

test("the axis of a chart ends at a round number", () => {
  expect([0, 1, 3, 41, 99, 100, 101, 4_100_000].map((n) => ceiling(n))).toEqual([1, 1, 4, 50, 100, 100, 200, 5_000_000]);
  expect(ceiling(5, 10_000)).toBe(10_000);
});

test("times of a rule", () => {
  const s = { days: 1, from: 0, to: 0 };
  expect(between(s, 0, 0)).toMatchObject({ from: 0, to: 1440 });
  expect(between(s, 1320, 0)).toMatchObject({ from: 1320, to: 0 });
  expect(timesId([])).toBe("always");
  expect(timesId([{ days: 127, from: 1320, to: 420 }])).toBe("night");
  expect(timesId([{ days: 127, from: 1320, to: 421 }])).toBe("own");
  // Sunday night reaches into Monday.
  const week = weekOf([{ days: 0b100_0000, from: 1320, to: 360 }]);
  expect([week[6]?.[22], week[6]?.[21], week[0]?.[5], week[0]?.[6], week[6]?.[5]]).toEqual([true, false, true, false, false]);
  expect(whenText({ times: [{ days: 31, from: 540, to: 1020 }], limit: { bytes: 5e9, per: "week" } })).toBe("Mon to Fri, 09:00 to 17:00, after 5 GB per week");
});

test("a draft becomes rules and back", () => {
  const draft = { ...draftOf({}), programs: ["C:\\a.exe", "C:\\b.exe"], where: "own" as const, addresses: "1.2.3.4\n internet ,", ports: " 80,443 " };
  const rules = rulesOf(draft);
  expect(rules.map((r) => [r.program, r.remote, r.port])).toEqual([["C:\\a.exe", "1.2.3.4, internet", "80, 443"], ["C:\\b.exe", "1.2.3.4, internet", "80, 443"]]);
  const [first] = rules;
  expect(first && rulesOf(draftOf(first))).toEqual([first]);
  expect(checkDraft(draftOf({}))).toMatch(/at least one program/);
  expect(checkDraft({ ...draft, what: "only", where: "any", ports: "" })).toMatch(/stay allowed/);
  expect(checkDraft({ ...draft, addresses: "1.2.3.4, www.example.com" })).toMatch(/www.example.com.* is not an address/);
  expect(checkDraft({ ...draft, everyone: true, when: { times: [], limit: { bytes: 1, per: "day" } } })).toMatch(/choose a program/);
  expect(checkDraft(draft)).toBeNull();
});
