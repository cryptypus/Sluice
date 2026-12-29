import type { ReactNode } from "react";
import { useMemo } from "react";
import type { Range, Slot } from "../lib/charts";
import { RANGES, slots, total, week } from "../lib/charts";
import { useSpeed, useSummary } from "../lib/live";
import { useFilter } from "../lib/prefs";
import { useShell } from "../lib/shell";
import { ago, bytes, count, day, DAYS, full, hour, period, place, rate, short } from "../lib/words";
import type { Series, Tone } from "../ui/charts";
import { Columns, CONNECTIONS, DATA, Heat, Legend, Lines, Panel, Ranking } from "../ui/charts";
import { Choices } from "../ui/controls";
import { Icon } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";

const FEW = 5;

export function Overview() {
  const [stored, setRange] = useFilter<Range>("overview-range", "1");
  const range = RANGES.some((r) => r.id === stored) ? stored : "1";
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="flex max-w-360 flex-col gap-4 px-5 pt-1 pb-6 max-[34rem]:px-3">
        <Now />
        <div className="pt-2">
          <Choices<Range> label="Period" value={range} onChange={setRange} choices={RANGES.map((r) => ({ id: r.id, name: r.name }))} />
        </div>
        <Past range={range} />
      </div>
    </div>
  );
}

function Big({ tone, name, value }: { tone?: Tone; name: string; value: string }) {
  return (
    <div className="min-w-0">
      <p className="flex items-center gap-1.5 text-quiet">
        {tone && <span aria-hidden className="h-0.5 w-3 rounded-full" style={{ background: `var(--${tone})` }} />}
        {name}
      </p>
      <p className="truncate text-xl font-semibold">{value}</p>
    </div>
  );
}

const age = (i: number, n: number, stepMs: number) => {
  const s = ((n - 1 - i) * stepMs) / 1000;
  return s < 1 ? "Now" : s < 60 ? `${s} s ago` : `${Math.floor(s / 60)} min${s % 60 ? ` ${s % 60} s` : ""} ago`;
};

/** What moves at this moment. */
function Now() {
  // As often as the service has a new value.
  const speed = useSpeed(2000);
  const shell = useShell();
  const samples = speed?.samples ?? [];
  const last = samples.at(-1) ?? [0, 0];
  const n = samples.length;
  return (
    <section aria-label="Right now" className="grid grid-cols-[minmax(0,1fr)_17rem] gap-x-8 gap-y-4 rounded-lg border border-line bg-panel p-4 max-[64rem]:grid-cols-1">
      <div className="flex min-w-0 flex-col gap-3">
        <div className="flex gap-10">
          <Big tone="received" name="Receiving" value={rate(last[1])} />
          <Big tone="sent" name="Sending" value={rate(last[0])} />
        </div>
        <Lines
          label={`Speed in the last 5 minutes. Now receiving ${rate(last[1])} and sending ${rate(last[0])}`}
          values={[samples.map((s) => s[1]), samples.map((s) => s[0])]}
          series={DATA}
          height={132}
          least={10_000}
          format={rate}
          ends={["5 min ago", "Now"]}
          when={(i) => age(i, n, speed?.step_ms ?? 2000)}
        />
      </div>
      <div className="flex min-w-0 flex-col gap-2">
        <h2 className="font-semibold">Fastest programs</h2>
        <Ranking
          tone="received"
          empty="No program moves data now."
          rows={(speed?.programs ?? []).slice(0, FEW).map((p) => ({
            key: p.program,
            icon: <ProgramIcon path={p.path} />,
            name: p.name,
            hint: `${p.name}: receives ${rate(p.received)}, sends ${rate(p.sent)}`,
            value: p.sent + p.received,
            text: rate(p.sent + p.received),
            open: () => {
              shell.go("programs", p.name);
            },
          }))}
        />
      </div>
    </section>
  );
}

const table = (all: Slot[], first: string, series: Series[], value: (s: Slot, t: Tone) => string) => ({
  head: [first, ...series.map((s) => s.name)],
  rows: all.map((s) => [period(s.from, s.to), ...series.map((x) => value(s, x.tone))]),
});

/** Charts of a chosen period. All of them use the same data. */
function Past({ range }: { range: Range }) {
  const shell = useShell();
  const data = useSummary(range);
  const all = useMemo(() => slots(data?.steps ?? [], range), [data, range]);
  const grid = useMemo(() => week(data?.steps ?? []), [data]);
  const today = range === "1";
  const label = (s: Slot) => (today ? hour(s.from) : day(s.from));
  const open = (i: number) => {
    const s = all[i];
    if (s) shell.go("activity", "", { from: s.from, to: s.to });
  };
  const columns = (values: (s: Slot) => number[]) => all.map((s) => ({ key: s.from, short: label(s), long: period(s.from, s.to), values: values(s) }));
  const blocked = [...(data?.programs ?? [])].filter((p) => p.blocked > 0).sort((a, b) => b.blocked - a.blocked);
  const toProgram = (name: string) => () => {
    shell.go("programs", name);
  };
  const tile = (icon: ReactNode, name: string, value: string) => (
    <div className="flex min-w-0 flex-col gap-1 p-4">
      <p className="flex items-center gap-1.5 text-quiet">
        {icon}
        {name}
      </p>
      <p className="truncate text-xl font-semibold">{value}</p>
    </div>
  );
  return (
    <div className={`grid grid-cols-2 gap-4 max-[52rem]:grid-cols-1 ${data ? "" : "opacity-60"}`}>
      <section aria-label="Totals" className="col-span-full grid grid-cols-4 divide-x divide-line rounded-lg border border-line bg-panel max-[52rem]:grid-cols-2 max-[52rem]:divide-x-0">
        {tile(<Icon name="live" />, "Connections", short(total(all, "allowed")))}
        {tile(<Icon name="block" />, "Blocked attempts", short(total(all, "blocked")))}
        {tile(<Icon name="in" />, "Received", bytes(total(all, "received")))}
        {tile(<Icon name="out" />, "Sent", bytes(total(all, "sent")))}
      </section>

      <Panel
        title="Connections"
        aside={<Legend series={[...CONNECTIONS].reverse()} />}
        table={table(all, today ? "Hour" : "Day", [...CONNECTIONS].reverse(), (s, t) => String(t === "blocked" ? s.blocked : s.allowed))}
      >
        <Columns label="Connections and blocked attempts" columns={columns((s) => [s.blocked, s.allowed])} series={CONNECTIONS} format={short} onPick={open} note="Click to see them" />
      </Panel>
      <Panel title="Data use" aside={<Legend series={DATA} />} table={table(all, today ? "Hour" : "Day", DATA, (s, t) => bytes(t === "sent" ? s.sent : s.received))}>
        <Columns label="Data use" columns={columns((s) => [s.received, s.sent])} series={DATA} format={bytes} />
      </Panel>

      <Panel title="Most data">
        <Ranking
          tone="received"
          empty="No program has used the network in this time."
          rows={(data?.programs ?? [])
            .filter((p) => p.sent + p.received > 0)
            .slice(0, FEW)
            .map((p) => ({ key: p.program, icon: <ProgramIcon path={p.path} />, name: p.name, hint: `${p.name}: received ${bytes(p.received)}, sent ${bytes(p.sent)}`, value: p.sent + p.received, text: bytes(p.sent + p.received), open: toProgram(p.name) }))}
        />
      </Panel>
      <Panel title="Most blocked">
        <Ranking
          tone="blocked"
          empty="Nothing was blocked in this time."
          rows={blocked.slice(0, FEW).map((p) => ({ key: p.program, icon: <ProgramIcon path={p.path} />, name: p.name, value: p.blocked, text: count(p.blocked, "attempt"), open: toProgram(p.name) }))}
        />
      </Panel>
      <Panel title="Contacted most">
        <Ranking
          tone="allowed"
          empty="No address was contacted in this time."
          rows={(data?.addresses ?? []).slice(0, FEW).map((a) => ({
            key: a.remote,
            icon: <Icon name="address" className="text-quiet" />,
            name: place(a.remote, a.host),
            hint: a.host ? `${a.host}, ${a.remote}` : a.remote,
            value: a.allowed + a.blocked,
            text: a.allowed ? `${short(a.allowed)}${a.blocked ? `, ${short(a.blocked)} blocked` : ""}` : `${short(a.blocked)} blocked`,
            open: () => {
              shell.go("activity", a.remote);
            },
          }))}
        />
      </Panel>
      <Panel title="New programs">
        {data && data.new_programs.length === 0 && <p className="py-2 text-quiet">No new program has used the network in this time.</p>}
        <ul className="-mx-2 flex flex-col">
          {data?.new_programs.slice(0, FEW).map((p) => (
            <li key={p.program}>
              <button type="button" className="flex w-full items-center gap-3 rounded px-2 py-1.5 text-left hover:bg-hover" onClick={toProgram(p.name)}>
                <ProgramIcon path={p.path} />
                <span className="min-w-0 flex-1 truncate" title={p.path}>
                  {p.name}
                </span>
                <span className="shrink-0 text-quiet" title={full(p.first_seen)}>
                  {ago(p.first_seen)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </Panel>
      {!today && (
        <Panel title="Busiest hours of the week" className="col-span-full" table={{ head: ["Hour", ...DAYS], rows: Array.from({ length: 24 }, (_, h) => [`${String(h).padStart(2, "0")}:00`, ...grid.map((r) => String(r[h] ?? 0))]) }}>
          <Heat
            label="Connections and attempts by weekday and hour"
            rows={grid}
            names={DAYS}
            format={(d, h, n) => `${DAYS[d]} ${String(h).padStart(2, "0")}:00: ${count(n, "connection or attempt", "connections and attempts")}`}
          />
        </Panel>
      )}
    </div>
  );
}
