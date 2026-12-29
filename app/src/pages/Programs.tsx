import { useEffect, useMemo, useState } from "react";
import { useData, useWorld } from "../lib/service";
import { useFilter } from "../lib/prefs";
import { programCommands } from "../lib/program-commands";
import { useShell } from "../lib/shell";
import { ago, full, rate, signer } from "../lib/words";
import type { Action } from "../types/Action";
import type { Mode } from "../types/Mode";
import type { ProgramRow } from "../types/ProgramRow";
import { useSpeed } from "../lib/live";
import { Choices, Filters, Select } from "../ui/controls";
import type { Column } from "../ui/List";
import { List } from "../ui/List";
import type { IconName } from "../ui/icons";
import { Labelled } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";
import { Split } from "../ui/Split";
import { Signer } from "../ui/Signer";
import { Strip } from "../ui/Strip";
import { ProgramDetails } from "./ProgramDetails";

type Show = "all" | "blocked" | "allowed" | "none";

/** What happens to a program, in words. The mode decides where no rule does. */
export function access(p: ProgramRow, mode: Mode): { text: string; blocked: boolean } {
  const one = (a: Action | null) => (a === "block" ? "blocked" : a === "ask" ? "asks" : a === "allow" ? "allowed" : "by mode");
  const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
  if (p.essential) return { text: "Always allowed", blocked: false };
  const ends = p.ends ? " for now" : "";
  if (p.outgoing === p.incoming) {
    if (p.outgoing) return { text: cap(one(p.outgoing)) + ends, blocked: p.outgoing !== "allow" };
    if (mode === "ask" || mode === "block_all") return { text: "Blocked by mode", blocked: true };
    return { text: p.more_rules ? "Own rules" : "", blocked: false };
  }
  // Say the more important half: what is blocked, or else what has a rule.
  const out = p.outgoing === "block" || (p.incoming !== "block" && p.outgoing !== null);
  const [side, action] = out ? ["Outgoing", p.outgoing] : ["Incoming", p.incoming];
  return { text: `${side} ${one(action)}${ends}`, blocked: action !== "allow" };
}

/** The icon beside that text, or none if there is no text. */
function accessIcon(p: ProgramRow, mode: Mode): IconName | null {
  if (p.waiting) return "waits";
  const a = access(p, mode);
  if (!a.text) return null;
  if (!p.outgoing && !p.incoming && p.more_rules && !a.blocked) return "rules";
  if (!a.blocked) return "allow";
  return p.outgoing !== "block" && p.incoming !== "block" && (p.outgoing === "ask" || p.incoming === "ask") ? "ask" : "block";
}

/** Whether a program belongs to one of the filters above the list. */
function belongs(p: ProgramRow, show: Show): boolean {
  const actions = [p.outgoing, p.incoming];
  switch (show) {
    case "all":
      return true;
    case "blocked":
      return actions.some((a) => a === "block" || a === "ask");
    case "allowed":
      return actions.includes("allow");
    case "none":
      return !actions.some(Boolean);
  }
}

export function Programs() {
  const shell = useShell();
  const { status } = useWorld();
  const { data } = useData("programs", { cmd: "programs", args: {} }, ["programs", "rules"]);
  const [show, setShow] = useFilter<Show>("programs-show", "all");
  const [group, setGroup] = useFilter<string>("programs-group", "");
  const [selected, setSelected] = useState<Set<number | string>>(new Set());
  const [last, setLast] = useState<number | null>(null);
  const [details, setDetails] = useState(false);
  const mode = status?.mode ?? "off";

  const groups = useMemo(() => [...new Set((data ?? []).map((p) => p.group).filter(Boolean))].sort(), [data]);
  const inGroup = groups.includes(group) ? group : "";
  const found = useMemo(() => {
    const words = shell.search.toLowerCase().split(/\s+/).filter(Boolean);
    return (data ?? []).filter((p) => {
      if (inGroup && p.group !== inGroup) return false;
      if (!words.length) return true;
      const text = `${p.name} ${p.path} ${signer(p.signature)} ${p.note} ${p.group}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
  }, [data, shell.search, inGroup]);
  const rows = useMemo(() => found.filter((p) => belongs(p, show)), [found, show]);
  const counts = useMemo(() => {
    const n = { all: 0, blocked: 0, allowed: 0, none: 0 };
    for (const p of found) for (const s of ["all", "blocked", "allowed", "none"] as const) if (belongs(p, s)) n[s]++;
    return n;
  }, [found]);

  const chosen = useMemo(() => (data ?? []).filter((p) => selected.has(p.id)), [data, selected]);
  const commands = useMemo(() => programCommands(chosen, shell, status?.may_edit), [chosen, shell, status?.may_edit]);
  const { setPageCommands } = shell;
  useEffect(() => {
    setPageCommands(commands);
  }, [commands, setPageCommands]);
  const current = chosen.length === 1 ? chosen[0] : data?.find((p) => p.id === last && selected.has(p.id));

  const speed = useSpeed(2000);
  const speeds = useMemo(() => new Map((speed?.programs ?? []).map((p) => [p.program, p])), [speed]);
  const sum = (p: ProgramRow) => {
    const s = speeds.get(p.id);
    return s ? s.sent + s.received : 0;
  };

  const columns: Column<ProgramRow>[] = [
    {
      id: "name",
      title: "Program",
      width: "minmax(10rem, 3fr)",
      value: (p) => p.name,
      cell: (p) => (
        <span className="flex items-center gap-3" title={p.path}>
          <ProgramIcon path={p.path} />
          <span className="truncate">{p.name}</span>
          {p.note && (
            <Labelled icon="note" className="shrink-[9999] text-quiet">
              {p.note}
            </Labelled>
          )}
        </span>
      ),
    },
    {
      id: "access",
      title: "Access",
      width: "minmax(7rem, 1fr)",
      value: (p) => (p.waiting ? "0" : access(p, mode).text || "~"),
      cell: (p) => {
        const a = access(p, mode);
        const icon = accessIcon(p, mode);
        if (!icon) return null;
        return (
          <Labelled icon={icon} className={a.blocked || p.waiting ? "text-blocked" : "text-quiet"}>
            {p.waiting ? "Waits for you" : a.text}
          </Labelled>
        );
      },
    },
    { id: "strip", title: "Last 60 minutes", width: "11.25rem", from: 40, cell: (p) => <Strip strip={p.strip} /> },
    { id: "speed", title: "Speed now", width: "5.5rem", right: true, from: 48, downFirst: true, value: sum, cell: (p) => (sum(p) ? rate(sum(p)) : null) },
    { id: "signer", title: "Signer", width: "minmax(8rem, 1fr)", from: 62, value: (p) => signer(p.signature), cell: (p) => <Signer of={p.signature} /> },
    { id: "seen", title: "Last seen", width: "6rem", right: true, from: 30, downFirst: true, value: (p) => p.last_seen, cell: (p) => <span title={full(p.last_seen)}>{ago(p.last_seen)}</span> },
  ];

  const filtered = Boolean(shell.search || inGroup || show !== "all");
  return (
    <Split
      label="Details"
      onClose={() => {
        setDetails(false);
      }}
      panel={
        details && current ? (
          <ProgramDetails
            key={current.id}
            row={current}
            onClose={() => {
              setDetails(false);
            }}
          />
        ) : null
      }
    >
      <Filters>
        <Choices<Show>
          label="Show"
          value={show}
          onChange={setShow}
          choices={[
            { id: "all", name: "All", icon: "all", count: counts.all },
            { id: "blocked", name: "Blocked", icon: "block", count: counts.blocked },
            { id: "allowed", name: "Allowed", icon: "allow", count: counts.allowed },
            { id: "none", name: "No rule", icon: "none", count: counts.none },
          ]}
        />
        {groups.length > 0 && (
          <Select
            aria-label="Group"
            value={inGroup}
            onChange={(e) => {
              setGroup(e.target.value);
            }}
          >
            <option value="">All groups</option>
            {groups.map((g) => (
              <option key={g}>{g}</option>
            ))}
          </Select>
        )}
      </Filters>
      <List
        id="programs"
        label="Programs"
        rows={rows}
        columns={columns}
        rowKey={(p) => p.id}
        sort={{ by: "seen", down: true }}
        view={`${show}|${inGroup}|${shell.search}`}
        selected={selected}
        onSelect={(keys, row) => {
          setSelected(keys);
          setLast(row?.id ?? null);
          if (keys.size === 1) setDetails(true);
        }}
        onOpen={() => {
          setDetails(true);
        }}
        onMenu={(row, at) => {
          const targets = selected.has(row.id) ? chosen : [row];
          shell.menu("Program", at, programCommands(targets, shell, status?.may_edit));
        }}
        emptyIcon={filtered ? "search" : "programs"}
        empty={data === null ? "Loading the programs." : filtered ? "No program matches this search and these filters." : "Programs appear here as soon as they use the network."}
      />
    </Split>
  );
}
