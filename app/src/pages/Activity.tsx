import { X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { run } from "../lib/actions";
import type { Command } from "../lib/commands";
import { historyCsv } from "../lib/export";
import { say } from "../lib/messages";
import { useFilter } from "../lib/prefs";
import { call, useData, useWorld } from "../lib/service";
import type { Period } from "../lib/shell";
import { useShell } from "../lib/shell";
import { bytes, count, day, directionIcon, full, hour, moment, protocol, signer, period as periodText, short, why } from "../lib/words";
import type { AlertRow } from "../types/AlertRow";
import type { HistoryRow } from "../types/HistoryRow";
import type { LiveConnection } from "../types/LiveConnection";
import type { Request } from "../types/Request";
import type { UsageRow } from "../types/UsageRow";
import type { Slot } from "../lib/charts";
import { midnight, slots } from "../lib/charts";
import { useSummary } from "../lib/live";
import type { Column as Bar } from "../ui/charts";
import { Columns, CONNECTIONS, DATA, Legend } from "../ui/charts";
import { Button, Choices, Filters, IconButton, Select, TabBar, Tabs } from "../ui/controls";
import type { Column } from "../ui/List";
import { List } from "../ui/List";
import { Labelled } from "../ui/icons";
import { ProgramName, useProgramPaths } from "../ui/ProgramIcon";

type View = "live" | "history" | "usage" | "files";
type Result = "all" | "blocked" | "allowed";

/** True if every word is part of the text. */
const has = (text: string, search: string) => {
  const lower = text.toLowerCase();
  return search.toLowerCase().split(/\s+/).every((w) => lower.includes(w));
};

export function Activity() {
  const [view, setView] = useFilter<View>("activity-view", "live");
  const tabs = (
    <Tabs<View>
      value={view}
      onChange={setView}
      choices={[
        { id: "live", name: "Open now", icon: "live" },
        { id: "history", name: "History", icon: "history" },
        { id: "usage", name: "Data use", icon: "usage" },
        { id: "files", name: "File changes", icon: "changes" },
      ]}
    />
  );
  switch (view) {
    case "history":
      return <History tabs={tabs} />;
    case "usage":
      return <Usage tabs={tabs} />;
    case "files":
      return <Files tabs={tabs} />;
    default:
      return <Live tabs={tabs} />;
  }
}

/** An address by its name if one is known, with the address itself beside it. */
const Address = ({ text, host }: { text: string; host?: string }) => (
  <span className="selectable" title={host ? `${host}, ${text}` : text}>
    {host && <span className="pr-2">{host}</span>}
    <span className={`font-mono text-sm ${host ? "text-quiet" : ""}`}>{text}</span>
  </span>
);

function PauseButton({ paused, onPaused }: { paused: boolean; onPaused: (p: boolean) => void }) {
  return (
    <Button
      icon={paused ? "resume" : "pause"}
      onClick={() => {
        onPaused(!paused);
      }}
    >
      {paused ? "Continue the list" : "Pause the list"}
    </Button>
  );
}

function Live({ tabs }: { tabs: React.ReactNode }) {
  const { search } = useShell();
  const [paused, setPaused] = useState(false);
  const path = useProgramPaths();
  const { data, reload } = useData("connections", { cmd: "connections", args: {} }, ["activity"], paused);
  // Connections that close do not tell anybody, so look again now and then.
  useEffect(() => {
    if (paused) return;
    const timer = setInterval(reload, 3000);
    return () => {
      clearInterval(timer);
    };
  }, [paused, reload]);
  const rows = useMemo(() => {
    const open = (data ?? []).filter((c) => c.remote !== null);
    return search ? open.filter((c) => has(`${c.name} ${c.host ?? ""} ${c.remote} ${c.remote_port} ${c.pid}`, search)) : open;
  }, [data, search]);
  const columns: Column<LiveConnection>[] = [
    { id: "name", title: "Program", width: "minmax(9rem, 1fr)", value: (c) => c.name, cell: (c) => <ProgramName path={path(c.program)} name={c.name} /> },
    { id: "remote", title: "Address", width: "minmax(8rem, 1.6fr)", value: (c) => c.host ?? c.remote ?? "", cell: (c) => <Address text={c.remote ?? ""} host={c.host} /> },
    { id: "port", title: "Port", width: "4rem", right: true, from: 30, value: (c) => c.remote_port ?? 0, cell: (c) => c.remote_port },
    { id: "protocol", title: "Protocol", width: "5rem", from: 42, value: (c) => c.protocol, cell: (c) => c.protocol.toUpperCase() },
    { id: "local", title: "Local port", width: "5.5rem", right: true, from: 44, value: (c) => c.local_port, cell: (c) => c.local_port },
    { id: "pid", title: "Process", width: "5rem", right: true, from: 34, value: (c) => c.pid, cell: (c) => c.pid },
  ];
  return (
    <>
      <TabBar tabs={tabs}>
        <PauseButton paused={paused} onPaused={setPaused} />
      </TabBar>
      <List
        id="live"
        label="Open connections"
        rows={rows}
        columns={columns}
        rowKey={(c) => `${c.pid}-${c.protocol}-${c.local}-${c.local_port}-${c.remote}-${c.remote_port}`}
        sort={{ by: "name", down: false }}
        view={search}
        emptyIcon={search ? "search" : "live"}
        empty={search ? "No open connection matches this search." : "Connections appear here while they are open."}
      />
    </>
  );
}

function historyRequest(result: Result, search: string, limit: number, period: Period | null, before: number | null = null): Request {
  return { cmd: "history", args: { ...(period && { since: period.from, until: period.to }), program: null, allowed: result === "all" ? null : result === "allowed", text: search.trim() || null, before, limit } };
}

function History({ tabs }: { tabs: React.ReactNode }) {
  const shell = useShell();
  const { search, period } = shell;
  const [paused, setPaused] = useState(false);
  const path = useProgramPaths();
  const [result, setResult] = useFilter<Result>("history-result", "all");
  const [limit, setLimit] = useState(1000);
  const { data } = useData("history", historyRequest(result, search, limit, period), ["activity"], paused);
  const rows = data ?? [];

  const save = async (kind: "csv" | "json") => {
    // Everything that matches, not only what is on the screen.
    const all: HistoryRow[] = [];
    for (;;) {
      const part = await call("history", historyRequest(result, search, 5000, period, all.at(-1)?.id ?? null));
      all.push(...part);
      if (part.length < 5000 || all.length >= 500_000) break;
    }
    const text = kind === "csv" ? historyCsv(all) : JSON.stringify(all, null, 2);
    const path = await run<string>("save_text", { name: `sluice-history.${kind}`, text });
    if (path) say({ text: `Saved ${count(all.length, "row")} to ${path}.` });
  };
  const { setPageCommands } = shell;
  useEffect(() => {
    const commands: Command[] = [
      { id: "export-csv", icon: "export", title: "Export history as CSV", run: () => void save("csv") },
      { id: "export-json", icon: "export", title: "Export history as JSON", run: () => void save("json") },
    ];
    setPageCommands(commands);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- save reads the current filters
  }, [setPageCommands, result, search, period]);

  const columns: Column<HistoryRow>[] = [
    { id: "time", title: "Time", width: "7.5rem", downFirst: true, value: (h) => h.id, cell: (h) => <span className="numbers" title={full(h.at)}>{moment(h.at)}</span> },
    { id: "result", title: "Result", width: "7rem", value: (h) => (h.allowed ? 1 : 0), cell: (h) => (h.allowed ? <Labelled icon="allow" className="text-quiet">Connected</Labelled> : <Labelled icon="block" className="text-blocked">Blocked</Labelled>) },
    { id: "name", title: "Program", width: "minmax(8rem, 1.2fr)", value: (h) => h.name, cell: (h) => <ProgramName path={path(h.program)} name={h.name} /> },
    { id: "remote", title: "Address", width: "minmax(8rem, 1.6fr)", from: 30, value: (h) => h.host ?? h.remote, cell: (h) => <Address text={h.remote} host={h.host} /> },
    { id: "port", title: "Port", width: "4rem", right: true, from: 38, value: (h) => h.port, cell: (h) => h.port },
    { id: "direction", title: "Direction", width: "6.5rem", from: 52, value: (h) => h.direction, cell: (h) => <Labelled icon={directionIcon(h.direction)}>{h.direction === "out" ? "Outgoing" : "Incoming"}</Labelled> },
    { id: "protocol", title: "Protocol", width: "5rem", from: 60, value: (h) => h.protocol, cell: (h) => protocol(h.protocol) },
    { id: "why", title: "Decided by", width: "8rem", from: 68, value: (h) => why(h.why), cell: (h) => <span className="text-quiet">{why(h.why)}</span> },
    { id: "count", title: "Count", width: "4rem", right: true, from: 44, downFirst: true, value: (h) => h.count, cell: (h) => h.count },
  ];
  return (
    <>
      <TabBar tabs={tabs}>
        <PauseButton paused={paused} onPaused={setPaused} />
        <Button
          icon="export"
          aria-haspopup="menu"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            shell.menu("Export", { x: r.right, y: r.bottom, right: true }, [
              { id: "csv", title: "CSV, for spreadsheets", run: () => void save("csv") },
              { id: "json", title: "JSON, for programs", run: () => void save("json") },
            ]);
          }}
        >
          Export
        </Button>
      </TabBar>
      <Today period={period} />
      <Filters>
        <Choices<Result>
          label="Result"
          value={result}
          onChange={setResult}
          choices={[
            { id: "all", name: "All", icon: "all" },
            { id: "blocked", name: "Blocked", icon: "block" },
            { id: "allowed", name: "Connected", icon: "allow" },
          ]}
        />
        {period && (
          <span className="flex h-(--control) items-center gap-1 rounded border border-line bg-selected pl-3">
            {periodText(period.from, period.to)}
            <IconButton
              name="Show all times"
              className="size-7"
              onClick={() => {
                shell.go("activity", search);
              }}
            >
              <X size={14} aria-hidden />
            </IconButton>
          </span>
        )}
      </Filters>
      <List
        id="history"
        label="History"
        rows={rows}
        columns={columns}
        rowKey={(h) => h.id}
        sort={{ by: "time", down: true }}
        view={`${result}|${search}|${limit}|${period?.from}`}
        emptyIcon={search || period || result !== "all" ? "search" : "history"}
        empty={search || period || result !== "all" ? "Nothing in the history matches this search and these filters." : "Connections and blocked attempts are kept here, one row per minute and address."}
      />
      {data && data.length === limit && (
        <div className="flex items-center gap-3 border-t border-line px-4 py-2">
          <span className="text-quiet">The newest {count(limit, "row")} are shown.</span>
          <Button
            onClick={() => {
              setLimit(Math.min(limit + 2000, 5000));
            }}
            disabled={limit >= 5000}
          >
            Show older rows
          </Button>
        </div>
      )}
    </>
  );
}

/** A number of bytes, with a bar that compares it to the largest in the list. */
function Amount({ value, most }: { value: number; most: number }) {
  return (
    <span className="flex items-center gap-3">
      <span aria-hidden className="h-1.5 min-w-0 flex-1 rounded bg-line/50">
        {value > 0 && <span className="block h-full min-w-0.5 rounded bg-quiet" style={{ width: `${(value / most) * 100}%` }} />}
      </span>
      <span className="w-14 shrink-0">{bytes(value)}</span>
    </span>
  );
}

/** Today by the hour. A click on an hour shows only that hour below. */
function Today({ period }: { period: Period | null }) {
  const shell = useShell();
  const data = useSummary("1");
  const all = useMemo(() => slots(data?.steps ?? [], "1"), [data]);
  const bars = all.map((s: Slot): Bar => ({ key: s.from, short: hour(s.from), long: periodText(s.from, s.to), values: [s.blocked, s.allowed] }));
  return (
    <section aria-label="Today" className="flex shrink-0 flex-col gap-1 px-5 pt-3 max-[34rem]:hidden">
      <div className="flex justify-between gap-4 text-sm text-quiet">
        <h2>Today by the hour</h2>
        <Legend series={[...CONNECTIONS].reverse()} />
      </div>
      <Columns
        label="Connections and blocked attempts today"
        columns={bars}
        series={CONNECTIONS}
        height={56}
        format={short}
        bare
        note={period ? undefined : "Click to see only this hour"}
        onPick={(i) => {
          const s = all[i];
          if (s) shell.go("activity", shell.search, period?.from === s.from ? null : { from: s.from, to: s.to });
        }}
      />
    </section>
  );
}

interface Sum {
  key: string;
  program: number;
  day: number | null;
  name: string;
  sent: number;
  received: number;
}

function Usage({ tabs }: { tabs: React.ReactNode }) {
  const { search } = useShell();
  const [days, setDays] = useFilter<string>("usage-days", "7");
  const [split, setSplit] = useFilter<"total" | "day">("usage-split", "total");
  const { data } = useData("usage", { cmd: "usage", args: { days: Number(days) } }, ["programs"]);
  const rows = useMemo(() => {
    const sums = new Map<string, Sum>();
    for (const u of (data ?? []) as UsageRow[]) {
      if (search && !has(u.name, search)) continue;
      const key = split === "day" ? `${u.program}-${u.day}` : String(u.program);
      const sum = sums.get(key) ?? { key, program: u.program, day: split === "day" ? u.day : null, name: u.name, sent: 0, received: 0 };
      sum.sent += u.sent;
      sum.received += u.received;
      sums.set(key, sum);
    }
    return [...sums.values()];
  }, [data, search, split]);
  const perDay = useMemo(() => {
    const all = Array.from({ length: Number(days) }, (_, i) => midnight(Number(days) - 1 - i));
    const sums = new Map(all.map((d) => [d, [0, 0]]));
    for (const u of data ?? []) {
      const sum = sums.get(u.day);
      if (!sum || (search && !has(u.name, search))) continue;
      sum[0] = (sum[0] ?? 0) + u.received;
      sum[1] = (sum[1] ?? 0) + u.sent;
    }
    return all.map((d): Bar => ({ key: d, short: day(d), long: periodText(d, d + 24 * 3_600_000), values: sums.get(d) ?? [] }));
  }, [data, days, search]);
  const path = useProgramPaths();
  // Both columns share one scale, so their bars can be compared.
  const most = useMemo(() => rows.reduce((max, u) => Math.max(max, u.sent, u.received), 0), [rows]);
  const columns: Column<Sum>[] = [
    { id: "name", title: "Program", width: "minmax(9rem, 1fr)", value: (u) => u.name, cell: (u) => <ProgramName path={path(u.program)} name={u.name} /> },
    ...(split === "day" ? [{ id: "day", title: "Day", width: "6rem", downFirst: true, value: (u: Sum) => u.day ?? 0, cell: (u: Sum) => day(u.day ?? 0) }] : []),
    { id: "received", title: "Received", width: "minmax(7rem, 1fr)", right: true, downFirst: true, value: (u) => u.received, cell: (u) => <Amount value={u.received} most={most} /> },
    { id: "sent", title: "Sent", width: "minmax(7rem, 1fr)", right: true, downFirst: true, value: (u) => u.sent, cell: (u) => <Amount value={u.sent} most={most} /> },
  ];
  return (
    <>
      <TabBar tabs={tabs} />
      <Filters>
        <Select
          aria-label="Period"
          value={days}
          onChange={(e) => {
            setDays(e.target.value);
          }}
        >
          <option value="1">Today</option>
          <option value="7">Last 7 days</option>
          <option value="30">Last 30 days</option>
        </Select>
        <Choices
          label="Split"
          value={split}
          onChange={setSplit}
          choices={[
            { id: "total", name: "Per program" },
            { id: "day", name: "Per day" },
          ]}
        />
        <span className="flex-1" />
        {days !== "1" && <Legend series={DATA} />}
      </Filters>
      {days !== "1" && (
        <section aria-label="Data use per day" className="shrink-0 px-5 max-[34rem]:hidden">
          <Columns label="Data use per day" columns={perDay} series={DATA} height={90} format={bytes} />
        </section>
      )}
      <List
        id="usage"
        label="Data use"
        rows={rows}
        columns={columns}
        rowKey={(u) => u.key}
        sort={{ by: "received", down: true }}
        view={`${search}|${split}|${days}`}
        emptyIcon={search ? "search" : "usage"}
        empty={search ? "No program matches this search." : "The amount of data per program appears here once programs use the network."}
      />
    </>
  );
}

function Files({ tabs }: { tabs: React.ReactNode }) {
  const { search } = useShell();
  const { data } = useData("alerts", { cmd: "alerts", args: {} }, ["activity"]);
  const { status } = useWorld();
  const path = useProgramPaths();
  const rows = (data ?? []).filter((a) => !search || has(a.name, search));
  const columns: Column<AlertRow>[] = [
    { id: "time", title: "Time", width: "7.5rem", downFirst: true, value: (a) => a.at, cell: (a) => <span className="numbers" title={full(a.at)}>{moment(a.at)}</span> },
    { id: "name", title: "Program", width: "minmax(9rem, 1fr)", value: (a) => a.name, cell: (a) => <ProgramName path={path(a.program)} name={a.name} /> },
    {
      id: "what",
      title: "What changed",
      width: "minmax(12rem, 2fr)",
      cell: (a) => {
        const same = signer(a.before) === signer(a.after);
        return same ? `The file. Signer as before: ${signer(a.after)}` : `The signer, from ${signer(a.before)} to ${signer(a.after)}`;
      },
    },
    { id: "result", title: "Result", width: "9rem", from: 44, value: (a) => (a.asked_again ? 0 : 1), cell: (a) => (a.asked_again ? <Labelled icon="ask" className="text-blocked">Asks again</Labelled> : <Labelled icon="allow" className="text-quiet">Still allowed</Labelled>) },
  ];
  return (
    <>
      <TabBar tabs={tabs} />
      <List
        id="files"
        label="File changes"
        rows={rows}
        columns={columns}
        rowKey={(a) => a.id}
        sort={{ by: "time", down: true }}
        view={search}
        emptyIcon={status && search ? "search" : "changes"}
        empty={status && search ? "No change matches this search." : "When the file of an allowed program changes, it is listed here."}
      />
    </>
  );
}
