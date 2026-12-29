import type { ReactNode } from "react";
import { useEffect, useId, useRef, useState } from "react";
import { ceiling } from "../lib/charts";
import { round } from "../lib/words";
import { IconButton } from "./controls";
import { Icon } from "./icons";

/** What a colour stands for. The same thing has the same colour everywhere. */
export type Tone = "received" | "sent" | "allowed" | "blocked";
const FILL: Record<Tone, string> = { received: "var(--received)", sent: "var(--sent)", allowed: "var(--allowed)", blocked: "var(--blocked)" };

export interface Series {
  tone: Tone;
  name: string;
}
export const DATA: Series[] = [
  { tone: "received", name: "Received" },
  { tone: "sent", name: "Sent" },
];
/** Blocked attempts stand on the baseline, where their height can be compared. */
export const CONNECTIONS: Series[] = [
  { tone: "blocked", name: "Blocked" },
  { tone: "allowed", name: "Connected" },
];

function useWidth() {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(600);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth) setWidth(el.clientWidth);
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);
  return [box, width] as const;
}

export function Legend({ series, line = false }: { series: Series[]; line?: boolean }) {
  return (
    <span className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-quiet">
      {series.map((s) => (
        <span key={s.tone} className="flex items-center gap-1.5">
          <span aria-hidden className={line ? "h-0.5 w-3 rounded-full" : "size-2 rounded-xs"} style={{ background: FILL[s.tone] }} />
          {s.name}
        </span>
      ))}
    </span>
  );
}

interface Tip {
  title: string;
  rows: { tone?: Tone; name: string; value: string }[];
  note?: string;
}

/** The values at one place. It follows the pointer and stays inside the chart. */
function Tooltip({ tip, x, width }: { tip: Tip; x: number; width: number }) {
  const left = x > width / 2;
  return (
    <div
      role="status"
      className="pointer-events-none absolute top-0 z-20 rounded border border-line bg-raised px-2.5 py-1.5 whitespace-nowrap"
      style={left ? { right: width - x + 10 } : { left: x + 10 }}
    >
      <p className="pb-0.5 text-sm text-quiet">{tip.title}</p>
      {tip.rows.map((r) => (
        <p key={r.name} className="flex items-center gap-1.5">
          {r.tone && <span aria-hidden className="h-0.5 w-2.5 rounded-full" style={{ background: FILL[r.tone] }} />}
          <span className="numbers font-semibold">{r.value}</span>
          <span className="text-quiet">{r.name}</span>
        </p>
      ))}
      {tip.note && <p className="pt-0.5 text-sm text-quiet">{tip.note}</p>}
    </div>
  );
}

/** Pointer and arrow keys choose one of `count` places from left to right. */
function usePlace(count: number, at: (x: number) => number, pick?: (i: number) => void) {
  const [place, setPlace] = useState<number | null>(null);
  const clamp = (i: number) => Math.max(0, Math.min(count - 1, i));
  const events = {
    tabIndex: 0,
    onPointerMove: (e: React.PointerEvent<HTMLElement>) => {
      setPlace(clamp(at(e.clientX - e.currentTarget.getBoundingClientRect().left)));
    },
    onPointerLeave: () => {
      setPlace(null);
    },
    onBlur: () => {
      setPlace(null);
    },
    onKeyDown: (e: React.KeyboardEvent) => {
      const now = place ?? count;
      const to = { ArrowLeft: now - 1, ArrowRight: place === null ? 0 : now + 1, Home: 0, End: count - 1 }[e.key];
      if (to !== undefined) setPlace(clamp(to));
      else if (e.key === "Escape" && place !== null) setPlace(null);
      else if (e.key === "Enter" && place !== null && pick) pick(place);
      else return;
      e.preventDefault();
      e.stopPropagation();
    },
  };
  return [place !== null && place < count ? place : null, events] as const;
}

const PAD = { left: 60, bottom: 20, top: 8 };

function Grid({ width, height, max, format }: { width: number; height: number; max: number; format: (n: number) => string }) {
  return (
    <>
      {[0, 0.5, 1].map((f) => {
        const y = PAD.top + (1 - f) * height;
        return (
          <g key={f}>
            <path d={`M${PAD.left} ${y}H${width}`} stroke="var(--border)" strokeWidth="1" />
            <text x={PAD.left - 8} y={y + 4} textAnchor="end" className="numbers fill-quiet text-sm">
              {round(format(max * f))}
            </text>
          </g>
        );
      })}
    </>
  );
}

/** Two lines over the last minutes, the newest value on the right. */
export function Lines({ label, values, series, height = 150, format, when, ends, least }: { label: string; values: number[][]; series: Series[]; height?: number; format: (n: number) => string; when: (i: number) => string; ends: [string, string]; least: number }) {
  const [box, width] = useWidth();
  const count = values[0]?.length ?? 0;
  const inner = Math.max(10, width - PAD.left - 6);
  const step = inner / Math.max(1, count - 1);
  const max = ceiling(Math.max(...values.flat(), 0), least);
  const x = (i: number) => PAD.left + i * step;
  const y = (v: number) => PAD.top + (1 - v / max) * height;
  const [place, events] = usePlace(count, (px) => Math.round((px - PAD.left) / step));
  return (
    <div ref={box} className="relative rounded" role="group" aria-label={`${label}. Arrow keys read single values.`} {...events}>
      <svg width={width} height={height + PAD.top + PAD.bottom} aria-hidden className="chart block max-w-full">
        <Grid width={width} height={height} max={max} format={format} />
        {values.map((v, s) => {
          const line = v.map((n, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(n).toFixed(1)}`).join("");
          const color = FILL[series[s]?.tone ?? "allowed"];
          return (
            <g key={series[s]?.tone}>
              {v.length > 0 && <path d={`${line}V${PAD.top + height}H${PAD.left}Z`} fill={color} opacity="0.1" />}
              <path d={line} fill="none" stroke={color} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
            </g>
          );
        })}
        {place !== null && (
          <>
            <path d={`M${x(place)} ${PAD.top}V${PAD.top + height}`} stroke="var(--quiet)" strokeWidth="1" />
            {values.map((v, s) => (
              <circle key={series[s]?.tone} cx={x(place)} cy={y(v[place] ?? 0)} r="4" fill={FILL[series[s]?.tone ?? "allowed"]} stroke="var(--panel)" strokeWidth="2" />
            ))}
          </>
        )}
        {ends.map((text, i) => (
          <text key={text} x={PAD.left + i * inner} y={height + PAD.top + 16} textAnchor={i ? "end" : "start"} className="fill-quiet text-sm">
            {text}
          </text>
        ))}
      </svg>
      {place !== null && <Tooltip x={x(place)} width={width} tip={{ title: when(place), rows: series.map((s, i) => ({ tone: s.tone, name: s.name, value: format(values[i]?.[place] ?? 0) })) }} />}
    </div>
  );
}

export interface Column {
  key: number;
  /** Under the column, if there is room. */
  short: string;
  /** In the tooltip and the table. */
  long: string;
  values: number[];
}

/** Stacked columns. A click or Enter opens what is behind one of them. */
export function Columns({ label, columns, series, height = 150, format, onPick, note, bare = false }: { label: string; columns: Column[]; series: Series[]; height?: number; format: (n: number) => string; onPick?: (i: number) => void; note?: string; bare?: boolean }) {
  const [box, width] = useWidth();
  const left = bare ? 0 : PAD.left;
  const slot = Math.max(1, (width - left) / Math.max(1, columns.length));
  const bar = Math.max(2, Math.min(24, slot * 0.68));
  const sums = columns.map((c) => c.values.reduce((a, b) => a + b, 0));
  const max = ceiling(Math.max(...sums, 0));
  // As many labels as fit side by side.
  const every = Math.ceil((Math.max(...columns.map((c) => c.short.length), 0) * 6.5 + 12) / slot);
  const [place, events] = usePlace(columns.length, (px) => Math.floor((px - left) / slot), onPick);
  const current = place === null ? undefined : columns[place];
  return (
    <div
      ref={box}
      className={`relative rounded ${onPick ? "cursor-pointer" : ""}`}
      role="group"
      aria-label={`${label}. Arrow keys read single columns${onPick ? ", Enter opens one" : ""}.`}
      {...events}
      onClick={() => {
        if (place !== null) onPick?.(place);
      }}
    >
      <svg width={width} height={height + PAD.top + PAD.bottom} aria-hidden className="chart block max-w-full">
        {bare ? <path d={`M0 ${PAD.top + height}H${width}`} stroke="var(--border)" strokeWidth="1" /> : <Grid width={width} height={height} max={max} format={format} />}
        {place !== null && <rect x={left + place * slot} y={PAD.top} width={slot} height={height} fill="var(--hover)" />}
        {columns.map((c, i) => {
          const x = left + i * slot + (slot - bar) / 2;
          let y = PAD.top + height;
          const top = c.values.findLastIndex((v) => v > 0);
          return c.values.map((v, s) => {
            if (v <= 0) return null;
            // Something that happened is never invisible.
            const h = Math.max(2, (v / max) * height);
            y -= h;
            const shape = s === top ? cap(x, y, bar, h) : `M${x} ${y + (s < top ? 2 : 0)}h${bar}V${y + h}h${-bar}Z`;
            if (s < top && h <= 3) return <path key={`${c.key}-${s}`} d={`M${x} ${y}h${bar}v${h}h${-bar}Z`} fill={FILL[series[s]?.tone ?? "allowed"]} />;
            return <path key={`${c.key}-${s}`} d={shape} fill={FILL[series[s]?.tone ?? "allowed"]} />;
          });
        })}
        {columns.map((c, i) => {
          const shown = bare ? i === 0 || i === columns.length - 1 : i % every === 0 && left + (i + 0.5) * slot + 18 < width;
          if (!shown) return null;
          const x = bare ? (i ? width : 0) : left + (i + 0.5) * slot;
          return (
            <text key={c.key} x={x} y={height + PAD.top + 16} textAnchor={bare ? (i ? "end" : "start") : "middle"} className="fill-quiet text-sm">
              {c.short}
            </text>
          );
        })}
      </svg>
      {place !== null && current && (
        <Tooltip x={left + (place + 0.5) * slot} width={width} tip={{ title: current.long, rows: series.map((s, i) => ({ tone: s.tone, name: s.name, value: format(current.values[i] ?? 0) })).reverse(), note }} />
      )}
    </div>
  );
}

/** A column with a round top and a square foot. */
function cap(x: number, y: number, w: number, h: number): string {
  const r = Math.min(4, w / 2, h);
  return `M${x} ${y + h}V${y + r}q0 ${-r} ${r} ${-r}h${w - 2 * r}q${r} 0 ${r} ${r}V${y + h}Z`;
}

const LEVELS = [0, 18, 38, 62, 100];
const shade = (level: number) => (level ? `color-mix(in oklab, var(--received) ${LEVELS[level]}%, var(--panel))` : "var(--hover)");

/** Hours of the week. The deeper the colour, the more happened. */
export function Heat({ label, rows, names, format }: { label: string; rows: number[][]; names: string[]; format: (day: number, hour: number, n: number) => string }) {
  // One busy hour must not make all others look empty, so the deepest colour
  // begins below the very top.
  const some = rows.flat().filter((n) => n > 0).sort((a, b) => a - b);
  const max = Math.max(some[Math.floor(some.length * 0.95)] ?? 1, 1);
  const [at, setAt] = useState<[number, number] | null>(null);
  const cell = at ? (rows[at[0]]?.[at[1]] ?? 0) : 0;
  return (
    <div className="flex flex-col gap-2">
      <div
        role="group"
        aria-label={`${label}. Arrow keys read single hours.`}
        tabIndex={0}
        className="grid grid-cols-[2.25rem_repeat(24,minmax(0,1fr))] gap-0.5 rounded"
        onPointerLeave={() => {
          setAt(null);
        }}
        onBlur={() => {
          setAt(null);
        }}
        onKeyDown={(e) => {
          const [d, h] = at ?? [0, -1];
          const to = { ArrowRight: [d, h + 1], ArrowLeft: [d, h - 1], ArrowDown: [d + 1, Math.max(h, 0)], ArrowUp: [d - 1, Math.max(h, 0)] }[e.key];
          if (!to) return;
          setAt([Math.max(0, Math.min(6, to[0] ?? 0)), Math.max(0, Math.min(23, to[1] ?? 0))]);
          e.preventDefault();
        }}
      >
        {rows.map((row, d) => [
          <span key={`n${d}`} aria-hidden className="self-center text-sm text-quiet">
            {names[d]}
          </span>,
          ...row.map((n, h) => (
            <span
              key={`${d}-${h}`}
              aria-hidden
              onPointerEnter={() => {
                setAt([d, h]);
              }}
              className={`h-5 rounded-xs ${at?.[0] === d && at[1] === h ? "outline-2 -outline-offset-1 outline-text" : ""}`}
              style={{ background: shade(n === 0 ? 0 : Math.min(4, 1 + Math.floor((n / max) * 4))) }}
            />
          )),
        ])}
        <span />
        {Array.from({ length: 24 }, (_, h) => (
          <span key={h} aria-hidden className="numbers overflow-visible text-sm whitespace-nowrap text-quiet">
            {h % 6 === 0 ? `${String(h).padStart(2, "0")}:00` : ""}
          </span>
        ))}
      </div>
      <div className="flex min-h-4 items-center justify-between text-sm text-quiet">
        <span role="status">{at ? format(at[0], at[1], cell) : ""}</span>
        <span className="flex items-center gap-1" aria-hidden>
          Fewer
          {LEVELS.map((_, i) => (
            <span key={i} className="size-2.5 rounded-xs" style={{ background: shade(i) }} />
          ))}
          More
        </span>
      </div>
    </div>
  );
}

export interface Rank {
  key: string | number;
  icon?: ReactNode;
  name: string;
  hint?: string;
  value: number;
  text: string;
  open?: () => void;
}

/** The largest few, each with a bar on one common scale. */
export function Ranking({ rows, tone, empty }: { rows: Rank[]; tone: Tone; empty: string }) {
  const max = Math.max(...rows.map((r) => r.value), 1);
  if (rows.length === 0) return <p className="py-2 text-quiet">{empty}</p>;
  return (
    <ul className="-mx-2 flex flex-col">
      {rows.map((r) => {
        const inside = (
          <>
            {r.icon}
            <span className="flex min-w-0 flex-1 flex-col gap-1">
              <span className="flex items-baseline gap-3">
                <span className="min-w-0 flex-1 truncate" title={r.hint ?? r.name}>
                  {r.name}
                </span>
                <span className="numbers shrink-0 text-quiet">{r.text}</span>
              </span>
              <span aria-hidden className="h-1 rounded-full bg-hover">
                <span className="block h-full min-w-1 rounded-full" style={{ width: `${(r.value / max) * 100}%`, background: FILL[tone] }} />
              </span>
            </span>
          </>
        );
        return (
          <li key={r.key}>
            {r.open ? (
              <button type="button" className="flex w-full items-center gap-3 rounded px-2 py-1.5 text-left hover:bg-hover" onClick={r.open}>
                {inside}
              </button>
            ) : (
              <div className="flex items-center gap-3 px-2 py-1.5">{inside}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** A part of a page with a chart. The same numbers are there as a table. */
export function Panel({ title, aside, table, className = "", children }: { title: string; aside?: ReactNode; table?: { head: string[]; rows: string[][] }; className?: string; children: ReactNode }) {
  const [asTable, setAsTable] = useState(false);
  const id = useId();
  return (
    <section aria-labelledby={id} className={`flex min-w-0 flex-col gap-3 rounded-lg border border-line bg-panel p-4 ${className}`}>
      <header className="flex min-h-6 items-center gap-3">
        <h2 id={id} className="min-w-0 flex-1 truncate font-semibold">
          {title}
        </h2>
        {aside}
        {table && (
          <IconButton
            name={asTable ? `Show ${title.toLowerCase()} as a chart` : `Show ${title.toLowerCase()} as a table`}
            aria-pressed={asTable}
            className="-my-1 -mr-1 size-6"
            onClick={() => {
              setAsTable(!asTable);
            }}
          >
            <Icon name={asTable ? "usage" : "table"} />
          </IconButton>
        )}
      </header>
      {asTable && table ? (
        <div className="max-h-60 overflow-auto" tabIndex={0} role="group" aria-label={title}>
          <table className="numbers w-full">
            <thead className="sticky top-0 bg-panel text-left text-quiet">
              <tr>
                {table.head.map((h, i) => (
                  <th key={h} scope="col" className={`pb-1 font-normal ${i ? "pl-4 text-right" : ""}`}>
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {table.rows.map((r) => (
                <tr key={r[0]} className="border-t border-line">
                  {r.map((c, i) => (
                    <td key={i} className={`py-1 ${i ? "pl-4 text-right" : ""}`}>
                      {c}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        children
      )}
    </section>
  );
}
