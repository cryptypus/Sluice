import type { HistoryRow } from "../types/HistoryRow";
import { protocol } from "./words";

/** Quotes a field if needed, and keeps spreadsheets from running it. */
export function csvField(value: string | number): string {
  let s = String(value);
  if (/^[=+\-@]/.test(s)) s = `'${s}`;
  return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

export function historyCsv(rows: HistoryRow[]): string {
  const head = ["time", "result", "direction", "protocol", "remote", "port", "count", "program"];
  const lines = rows.map((r) =>
    [
      new Date(r.at).toISOString(),
      r.allowed ? "allowed" : "blocked",
      r.direction,
      protocol(r.protocol),
      r.remote,
      r.port,
      r.count,
      r.name,
    ].map(csvField),
  );
  return [head, ...lines].map((l) => l.join(",")).join("\r\n") + "\r\n";
}
