import { useMemo, useState } from "react";
import { run } from "../lib/actions";
import type { Known } from "../lib/programs";
import { usePrograms } from "../lib/programs";
import { count } from "../lib/words";
import { Button, Empty } from "./controls";
import { Icon } from "./icons";
import { ProgramIcon } from "./ProgramIcon";

const MOST = 150;

/** A list of programs to tick. `single` keeps only the last one. */
export function ProgramPicker({ chosen, onChange, single = false, className = "h-64" }: { chosen: string[]; onChange: (paths: string[]) => void; single?: boolean; className?: string }) {
  const { all, loading, nameOf } = usePrograms();
  const [search, setSearch] = useState("");
  const has = (path: string) => chosen.some((c) => c.toLowerCase() === path.toLowerCase());
  const found = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return all.filter((p) => words.every((w) => `${p.name} ${p.path} ${p.group}`.toLowerCase().includes(w)));
  }, [all, search]);
  const groups = useMemo(() => [...new Set(all.map((p) => p.group).filter(Boolean))].sort(), [all]);
  // Files that were chosen by hand are in no list.
  const extra = chosen.filter((c) => !all.some((p) => p.path.toLowerCase() === c.toLowerCase())).map((path): Known => ({ path, name: nameOf(path), group: "", id: null }));
  const toggle = (path: string) => {
    onChange(has(path) ? chosen.filter((c) => c.toLowerCase() !== path.toLowerCase()) : single ? [path] : [...chosen, path]);
  };
  const pick = async () => {
    const path = await run<string>("pick_program");
    if (path && !has(path)) toggle(path);
  };
  const part = (title: string, rows: Known[]) =>
    rows.length > 0 && (
      <fieldset className="flex flex-col">
        <legend className="px-2 pt-2 pb-1 text-sm text-quiet">{title}</legend>
        {rows.map((p) => (
          <label key={p.path} className="flex min-h-8 items-center gap-3 rounded px-2 hover:bg-hover has-checked:bg-selected has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-accent" title={p.path}>
            <input
              type="checkbox"
              className="size-4 shrink-0 accent-accent outline-none"
              checked={has(p.path)}
              onChange={() => {
                toggle(p.path);
              }}
            />
            <ProgramIcon path={p.path} />
            <span className="min-w-0 flex-1 truncate">{p.name}</span>
          </label>
        ))}
      </fieldset>
    );
  const seen = found.filter((p) => p.id !== null).slice(0, MOST);
  const rest = found.filter((p) => p.id === null).slice(0, MOST - seen.length);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <label className="flex h-(--control) min-w-40 flex-1 items-center gap-2 rounded border border-line bg-panel px-2.5 text-quiet focus-within:border-accent">
          <Icon name="search" />
          <input
            type="search"
            aria-label="Search programs to choose"
            placeholder={`Search ${count(all.length, "program")}`}
            spellCheck={false}
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
            }}
            onKeyDown={(e) => {
              // Enter would send the form around it.
              if (e.key === "Enter") e.preventDefault();
            }}
            className="w-full min-w-0 bg-transparent text-text outline-none placeholder:text-quiet"
          />
        </label>
        <Button icon="file" onClick={() => void pick()}>
          Choose file
        </Button>
      </div>
      {!single && groups.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {groups.map((g) => (
            <Button
              key={g}
              icon="group"
              className="h-7"
              onClick={() => {
                onChange([...chosen, ...all.filter((p) => p.group === g && !has(p.path)).map((p) => p.path)]);
              }}
            >
              All of {g}
            </Button>
          ))}
        </div>
      )}
      <div className={`overflow-y-auto rounded border border-line p-1 ${className}`}>
        {part("Chosen from a file", extra)}
        {part("Uses the network", seen)}
        {part("Installed", rest)}
        {found.length === 0 && <Empty icon="search">{loading ? "Looking for programs." : "No program matches this search. Use \u201cChoose file\u201d for any other."}</Empty>}
        {found.length > MOST && <p className="px-2 py-2 text-sm text-quiet">{count(found.length - MOST, "more program")}. Type to find them.</p>}
      </div>
    </div>
  );
}
