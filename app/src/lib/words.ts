import type { Action } from "../types/Action";
import type { Direction } from "../types/Direction";
import type { Lifetime } from "../types/Lifetime";
import type { Mode } from "../types/Mode";
import type { Schedule } from "../types/Schedule";
import type { Signature } from "../types/Signature";
import type { Status } from "../types/Status";
import type { Why } from "../types/Why";
import type { IconName } from "../ui/icons";

const number = new Intl.NumberFormat();

export const count = (n: number, one: string, many = `${one}s`) => `${number.format(n)} ${n === 1 ? one : many}`;

export const MODES: { id: Mode; name: string; text: string; icon: IconName }[] = [
  { id: "block_chosen", name: "Block chosen programs", text: "Everything can connect, except the programs you block.", icon: "chosen" },
  { id: "ask", name: "Ask for new programs", text: "A new program is blocked until you answer.", icon: "ask" },
  { id: "block_all", name: "Block everything except allowed", text: "Only programs you allowed can connect. No questions.", icon: "strict" },
  { id: "off", name: "Off", text: "Nothing is blocked. All filters are removed.", icon: "off" },
];

/** The state in a few words, always visible in the title bar. */
export function describe(status: Status | null): string {
  if (!status) return "Protection is off";
  if (status.paused_until !== null) return `Paused until ${clock(status.paused_until)}`;
  if (status.mode !== "off" && !status.protecting) return "Protection is off";
  switch (status.mode) {
    case "off":
      return "Not blocking anything";
    case "block_chosen":
      return status.blocked_programs === 0 ? "Blocking no programs" : `Blocking ${count(status.blocked_programs, "program")}`;
    case "ask":
      return "Asking about new programs";
    case "block_all":
      return "Only allowed programs";
  }
}

/** The icon beside that text. */
export function describeIcon(status: Status | null): IconName {
  if (!status) return "problem";
  if (status.paused_until !== null) return "pause";
  if (status.mode !== "off" && !status.protecting) return "problem";
  return MODES.find((m) => m.id === status.mode)?.icon ?? "off";
}

export const ACTION: Record<Action, string> = { allow: "Allowed", block: "Blocked", ask: "Ask" };

export const directionIcon = (d: Direction | null): IconName => d ?? "both";

export function signer(s: Signature): string {
  switch (s.kind) {
    case "valid":
      return s.signer;
    case "unsigned":
      return "Not signed";
    case "invalid":
      return "Signature is not valid";
    case "unknown":
      return "Not checked yet";
  }
}

export function why(w: Why | null): string {
  switch (w?.kind) {
    case undefined:
      return "No rule applies";
    case "loopback":
      return "Inside this PC";
    case "windows":
      return "Windows needs it";
    case "rule":
      return `Rule ${w.id}`;
    case "blocklist":
      return `Blocklist ${w.id}`;
    case "mode":
      return "The mode";
  }
}

export function lifetime(l: Lifetime): string {
  switch (l.kind) {
    case "always":
      return "Always";
    case "until":
      return `Until ${moment(l.at)}`;
    case "process":
      return "Until the program ends";
  }
}

export const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

export const minutes = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

export function schedule(s: Schedule): string {
  const days = s.days === 127 ? "Every day" : s.days === 0b1_1111 ? "Mon to Fri" : DAYS.filter((_, i) => s.days & (1 << i)).join(", ");
  if (s.from === 0 && s.to === 1440) return `${days}, all day`;
  return `${days}, ${minutes(s.from)} to ${minutes(s.to)}`;
}

export const protocol = (n: number) => (n === 6 ? "TCP" : n === 17 ? "UDP" : String(n));

export const endpoint = (address: string, port: number) => (address.includes(":") ? `[${address}]:${port}` : `${address}:${port}`);

const timeFormat = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
const dayFormat = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const fullFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

export const clock = (ms: number) => timeFormat.format(ms);
export const day = (ms: number) => dayFormat.format(ms);
export const full = (ms: number) => fullFormat.format(ms);

/** Today as a time, otherwise with the day. */
export const moment = (ms: number) =>
  new Date(ms).toDateString() === new Date().toDateString() ? clock(ms) : `${day(ms)}, ${clock(ms)}`;

export function ago(ms: number, now = Date.now()): string {
  const m = Math.floor((now - ms) / 60_000);
  if (m < 1) return "Now";
  if (m < 60) return `${m} min ago`;
  if (m < 24 * 60) return `${Math.floor(m / 60)} h ago`;
  return day(ms);
}

export function duration(ms: number): string {
  const m = Math.floor(ms / 60_000);
  if (m < 1) return "Less than a minute";
  if (m < 60) return count(m, "minute");
  if (m < 48 * 60) return `${count(Math.floor(m / 60), "hour")} ${m % 60} min`;
  return count(Math.floor(m / 1440), "day");
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function bytes(n: number): string {
  let i = 0;
  while (n >= 1000 && i < UNITS.length - 1) {
    n /= 1000;
    i++;
  }
  return `${i === 0 || n >= 100 ? Math.round(n) : n.toFixed(1)} ${UNITS[i]}`;
}

export const rate = (n: number) => `${bytes(n)}/s`;

/** The same for the axis of a chart, where numbers are round: 5 MB, not 5.0 MB. */
export const round = (text: string) => text.replace(/\.0(?= )/, "");

const hourFormat = new Intl.DateTimeFormat(undefined, { hour: "numeric" });
export const hour = (ms: number) => hourFormat.format(ms);

const compactFormat = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });
/** 9,870 stays as it is, 12,900 becomes 12.9K. */
export const short = (n: number) => (n < 10_000 ? number.format(n) : compactFormat.format(n));

const weekdayFormat = new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", month: "short" });
/** An hour or a day, in words. */
export const period = (from: number, to: number) => (to - from > 2 * 3_600_000 ? weekdayFormat.format(from) : `${dayFormat.format(from)}, ${clock(from)} to ${clock(to)}`);

/** An address by its name, if one is known. */
export const place = (remote: string, host?: string) => host ?? remote;

export const fileName = (path: string) => path.split("\\").pop() ?? path;

export function describeStrip(strip: string): string {
  if (!strip) return "No traffic in the last hour";
  const allowed = [...strip].filter((c) => c === "1" || c === "3").length;
  const blocked = [...strip].filter((c) => c === "2" || c === "3").length;
  const parts = [];
  if (allowed) parts.push(`connected in ${count(allowed, "minute")}`);
  if (blocked) parts.push(`blocked in ${count(blocked, "minute")}`);
  const text = parts.join(", ");
  return `Last hour: ${text}`;
}
