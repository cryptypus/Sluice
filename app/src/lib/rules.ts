/** What the rule builder and the first setup have in common. */
import type { Action } from "../types/Action";
import type { DataLimit } from "../types/DataLimit";
import type { Direction } from "../types/Direction";
import type { Lifetime } from "../types/Lifetime";
import type { Per } from "../types/Per";
import type { Protocol } from "../types/Protocol";
import type { Rule } from "../types/Rule";
import type { Schedule } from "../types/Schedule";
import { bytes, count, moment, round, schedule } from "./words";

/** When a rule works. No times means always. Both together mean both. */
export interface When {
  times: Schedule[];
  limit: DataLimit | null;
}
export const ALWAYS: When = { times: [], limit: null };

const DAY = 1440;
export const TIMES = [
  { id: "always", name: "Always", times: [] },
  { id: "work", name: "Working hours", times: [{ days: 0b001_1111, from: 540, to: 1020 }] },
  { id: "evening", name: "Evenings", times: [{ days: 127, from: 1080, to: 1380 }] },
  { id: "night", name: "Nights", times: [{ days: 127, from: 1320, to: 420 }] },
  { id: "weekend", name: "Weekends", times: [{ days: 0b110_0000, from: 0, to: DAY }] },
] as const satisfies { id: string; name: string; times: Schedule[] }[];
export type TimesId = (typeof TIMES)[number]["id"] | "own";

const same = (a: readonly Schedule[], b: readonly Schedule[]) => a.length === b.length && a.every((s, i) => s.days === b[i]?.days && s.from === b[i].from && s.to === b[i].to);
/** The ready-made choice with these times, or "own". */
export const timesId = (times: Schedule[]): TimesId => TIMES.find((t) => same(t.times, times))?.id ?? "own";

/** Midnight ends a day that began at midnight, and begins any other night. */
export function between(s: Schedule, from: number, to: number): Schedule {
  const end = to % DAY;
  return { ...s, from, to: end === 0 && from === 0 ? DAY : end };
}

/** Whether the times cover each hour of the week, at least in part. */
export function weekOf(times: Schedule[]): boolean[][] {
  const on = (day: number, minute: number) =>
    times.some((s) => {
      const has = (d: number) => (s.days & (1 << (d % 7))) !== 0;
      if (s.from < s.to) return has(day) && minute >= s.from && minute < s.to;
      return (has(day) && minute >= s.from) || (has(day + 6) && minute < s.to);
    });
  return Array.from({ length: 7 }, (_, d) => Array.from({ length: 24 }, (_, h) => times.length === 0 || [0, 15, 30, 45].some((m) => on(d, h * 60 + m))));
}

export const PORTS = [
  { id: "all", name: "All", ports: "" },
  { id: "web", name: "Web", ports: "80, 443" },
  { id: "mail", name: "Mail", ports: "25, 110, 143, 465, 587, 993, 995" },
  { id: "remote", name: "Remote control", ports: "22, 3389, 5900" },
] as const;

/** "only" becomes two rules: allow this, block the rest. */
export type What = Action | "only";
export type Where = "any" | "internet" | "local" | "own";

/** Everything the rule builder asks for. */
export interface Draft {
  what: What;
  name: string;
  everyone: boolean;
  programs: string[];
  direction: Direction | "both";
  where: Where;
  addresses: string;
  ports: string;
  protocol: Protocol | "any";
  when: When;
  lifetime: Lifetime;
  profile: number | null;
}

export function draftOf(r: Partial<Rule>): Draft {
  const remote = r.remote ?? "";
  const where = remote === "" ? "any" : remote === "internet" || remote === "local" ? remote : "own";
  return {
    what: r.action ?? "block",
    name: r.name ?? "",
    everyone: r.id !== undefined && !r.program,
    programs: r.program ? [r.program] : [],
    direction: r.direction ?? "both",
    where,
    addresses: where === "own" ? remote : "",
    ports: r.port ?? "",
    protocol: r.protocol ?? "any",
    when: { times: [...(r.schedule ? [r.schedule] : []), ...(r.more_times ?? [])], limit: r.limit ?? null },
    lifetime: r.lifetime ?? { kind: "always" },
    profile: r.profile ?? null,
  };
}

const items = (text: string) => text.split(/[,;\n]/).map((s) => s.trim()).filter(Boolean);

export function whenOf(when: When): Pick<Rule, "schedule" | "more_times" | "limit"> {
  const [first = null, ...more] = when.times;
  return { schedule: first, ...(more.length && { more_times: more }), ...(when.limit && { limit: when.limit }) };
}

export const NEW_RULE: Omit<Rule, "action" | "program"> = {
  id: 0,
  direction: null,
  remote: null,
  port: null,
  protocol: null,
  lifetime: { kind: "always" },
  schedule: null,
  profile: null,
  enabled: true,
  created: 0,
  origin: "user",
};

/** The rules that a draft stands for, one per program. */
export function rulesOf(d: Draft): Rule[] {
  const programs = d.everyone ? [null] : d.programs;
  return programs.flatMap((program): Rule[] => {
    const base: Rule = {
      ...NEW_RULE,
      ...whenOf(d.when),
      action: d.what === "only" ? "allow" : d.what,
      program,
      direction: d.direction === "both" ? null : d.direction,
      remote: d.where === "any" ? null : d.where === "own" ? items(d.addresses).join(", ") || null : d.where,
      port: items(d.ports).join(", ") || null,
      protocol: d.protocol === "any" ? null : d.protocol,
      lifetime: d.lifetime,
      profile: d.profile,
      ...(d.name.trim() && { name: d.name.trim() }),
    };
    if (d.what !== "only") return [base];
    return [base, { ...base, action: "block", remote: null, port: null, protocol: null }];
  });
}

const IP = /^(?:\d{1,3}(?:\.\d{1,3}){3}|[0-9a-f:.]*:[0-9a-f:.]*)$/i;
export const isAddress = (text: string) => IP.test(text.trim());

function isPlace(text: string): boolean {
  if (/^(internet|local)$/i.test(text)) return true;
  const [address = "", bits, ...rest] = text.split("/");
  const parts = bits === undefined ? address.split("-") : [address];
  return rest.length === 0 && parts.length <= 2 && parts.every(isAddress) && (bits === undefined || /^\d{1,3}$/.test(bits));
}

function isPort(text: string): boolean {
  if (!/^\d+\s*(-\s*\d+)?$/.test(text)) return false;
  const [a = 0, b = a] = text.split("-").map(Number);
  return a > 0 && a <= b && b <= 65535;
}

/** Finds the mistakes that can be seen without the service. */
export function check(rule: Rule): string | null {
  if (!rule.program && !rule.remote && !rule.port && !rule.protocol) return "Choose a program, an address, a port or a protocol. To cover everything, change the mode instead.";
  const place = items(rule.remote ?? "").find((p) => !isPlace(p));
  if (place) return `\u201c${place}\u201d is not an address. Names such as example.com do not work here, because their addresses change.`;
  if (items(rule.port ?? "").some((p) => !isPort(p))) return "A port is a number from 1 to 65535, or a range such as 6000-7000.";
  const times = [...(rule.schedule ? [rule.schedule] : []), ...(rule.more_times ?? [])];
  if (times.some((t) => t.days === 0)) return "Choose at least one day.";
  if (times.some((t) => t.from === t.to)) return "The two times must be different.";
  if (rule.limit) {
    if (!rule.program) return "A data limit counts what one program uses, so choose a program.";
    if (rule.action === "allow") return "A data limit can block or ask, but not allow.";
    if (!(rule.limit.bytes >= 1)) return "The data limit must be more than nothing.";
  }
  if (rule.lifetime?.kind === "until" && rule.lifetime.at <= Date.now()) return "The end of the rule must be in the future.";
  return null;
}

/** The first thing that is missing or wrong in a draft. */
export function checkDraft(d: Draft): string | null {
  if (!d.everyone && d.programs.length === 0) return "Choose at least one program, or every program.";
  if (d.where === "own" && items(d.addresses).length === 0) return "Enter at least one address, or choose another place.";
  if (d.what === "only") {
    if (d.everyone) return "Choose the programs for this. To block everything else on the PC, change the mode instead.";
    if (d.where === "any" && !d.ports.trim() && d.protocol === "any") return "Choose the place or the ports that stay allowed.";
  }
  for (const r of rulesOf(d)) {
    const bad = check(r);
    if (bad) return bad;
  }
  return null;
}

// ---- in words ------------------------------------------------------------

export const PER: Record<Per, string> = { day: "day", week: "week", month: "month" };

export function limitText(l: DataLimit): string {
  return `after ${round(bytes(l.bytes))} per ${PER[l.per]}`;
}

export const placeText = (remote: string) => remote.replace(/\binternet\b/i, "the internet").replace(/\blocal\b/i, "the local network");

/** When a rule works, such as "Mon to Fri, 09:00 to 17:00". */
export function whenText(when: When): string {
  const parts = [when.times.map(schedule).join("; "), when.limit ? limitText(when.limit) : ""].filter(Boolean);
  const text = parts.join(", ") || "always";
  return text.charAt(0).toUpperCase() + text.slice(1);
}

const listed = (names: string[]) => (names.length <= 3 ? names.join(", ").replace(/, ([^,]*)$/, " and $1") : `${names.slice(0, 2).join(", ")} and ${count(names.length - 2, "more program")}`);

/** A draft as one sentence. */
export function sentence(d: Draft, nameOf: (path: string) => string): string {
  const who = d.everyone ? "every program" : d.programs.length ? listed(d.programs.map(nameOf)) : "the chosen programs";
  const place = { any: "any address", internet: "the internet", local: "the local network", own: count(Math.max(items(d.addresses).length, 1), "chosen address", "chosen addresses") }[d.where];
  const ports = d.ports.trim() ? ` on ${items(d.ports).length === 1 && !d.ports.includes("-") ? "port" : "ports"} ${items(d.ports).join(", ")}` : "";
  const protocol = d.protocol === "any" ? "" : ` over ${d.protocol.toUpperCase()}`;
  const connect = (ing: boolean) =>
    ({ out: ing ? "connecting to" : "connect to", in: ing ? "accepting connections from" : "accept connections from", both: ing ? "any connection with" : "connect in both directions with" })[d.direction];
  const target = `${place}${ports}${protocol}`;
  const start = {
    block: `Blocks ${who} from ${connect(true)} ${target}`,
    ask: `Blocks ${who} from ${connect(true)} ${target}, and asks you`,
    allow: `Lets ${who} ${connect(false)} ${target}`,
    only: `Lets ${who} ${connect(false)} ${target}, and blocks everything else`,
  }[d.what];
  const when = d.when.times.length || d.when.limit ? `. When: ${whenText(d.when)}` : "";
  const end = d.lifetime.kind === "until" ? `. Ends ${moment(d.lifetime.at)}` : d.lifetime.kind === "process" ? ". Ends with the program" : "";
  return `${start}${when}${end}.`;
}
