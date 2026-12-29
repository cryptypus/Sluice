/** The numbers behind the charts, kept apart so they can be tested. */
import type { Step } from "../types/Step";

export const HOUR = 3_600_000;

/** Local midnight, some days before today. */
export function midnight(daysAgo = 0, now = Date.now()): number {
  const d = new Date(now);
  // The date does the counting, so days with 23 or 25 hours are right too.
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() - daysAgo).getTime();
}

export const RANGES = [
  { id: "1", name: "Today" },
  { id: "7", name: "7 days" },
  { id: "30", name: "30 days" },
] as const;
export type Range = (typeof RANGES)[number]["id"];

/** One column of a chart: a time and what happened in it. */
export interface Slot {
  from: number;
  to: number;
  allowed: number;
  blocked: number;
  sent: number;
  received: number;
}

/** The hours of today, or whole days. Slots without data are there too. */
export function slots(steps: Step[], range: Range, now = Date.now()): Slot[] {
  const days = Number(range);
  const all: Slot[] = [];
  const empty = { allowed: 0, blocked: 0, sent: 0, received: 0 };
  if (days === 1) {
    const end = midnight(-1, now);
    for (let from = midnight(0, now); from < end; from += HOUR) all.push({ from, to: from + HOUR, ...empty });
  } else for (let d = days - 1; d >= 0; d--) all.push({ from: midnight(d, now), to: midnight(d - 1, now), ...empty });
  let i = 0;
  for (const s of steps) {
    while (i < all.length - 1 && s.at >= (all[i]?.to ?? 0)) i++;
    const slot = all[i];
    if (!slot || s.at < slot.from || s.at >= slot.to) continue;
    slot.allowed += s.allowed;
    slot.blocked += s.blocked;
    slot.sent += s.sent;
    slot.received += s.received;
  }
  return all;
}

/** Connections and attempts per weekday (Monday first) and hour. */
export function week(steps: Step[]): number[][] {
  const grid = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0));
  for (const s of steps) {
    const d = new Date(s.at);
    const row = grid[(d.getDay() + 6) % 7];
    const hour = d.getHours();
    if (row) row[hour] = (row[hour] ?? 0) + s.allowed + s.blocked;
  }
  return grid;
}

/** A round number at or above `max`, so that the axis has clean steps. */
export function ceiling(max: number, least = 1): number {
  const n = Math.max(max, least);
  const power = 10 ** Math.floor(Math.log10(n));
  return ([1, 2, 4, 5, 10].find((f) => f * power >= n * 0.999) ?? 10) * power;
}

export const total = (all: Slot[], what: "allowed" | "blocked" | "sent" | "received") => all.reduce((sum, s) => sum + s[what], 0);
