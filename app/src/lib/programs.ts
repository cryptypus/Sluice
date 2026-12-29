/** All programs that can be chosen: seen on the network, or installed. */
import { useEffect, useMemo, useState } from "react";
import { run } from "./actions";
import { useData } from "./service";
import { fileName } from "./words";

export interface Known {
  path: string;
  name: string;
  group: string;
  /** Has used the network. Its number in the service. */
  id: number | null;
}

let installed: Promise<{ name: string; path: string }[]> | null = null;

export function usePrograms(): { all: Known[]; loading: boolean; nameOf: (path: string) => string } {
  const { data } = useData("programs", { cmd: "programs", args: {} }, ["programs"]);
  const [more, setMore] = useState<{ name: string; path: string }[] | null>(null);
  useEffect(() => {
    let current = true;
    // Reading the Start menu takes a moment, so once per window is enough.
    installed ??= run<{ name: string; path: string }[]>("installed_programs").then((list) => list ?? []);
    void installed.then((list) => {
      if (current) setMore(list);
    });
    return () => {
      current = false;
    };
  }, []);
  const all = useMemo(() => {
    const names = new Map((more ?? []).map((p) => [p.path.toLowerCase(), p]));
    const seen = (data ?? [])
      // Windows needs these, so they cannot be blocked.
      .filter((p) => !p.essential && p.path !== "System")
      .map((p): Known => ({ path: p.path, name: names.get(p.path.toLowerCase())?.name ?? p.name, group: p.group, id: p.id }));
    const paths = new Set(seen.map((p) => p.path.toLowerCase()));
    const rest = (more ?? []).filter((p) => !paths.has(p.path.toLowerCase())).map((p): Known => ({ ...p, group: "", id: null }));
    const byName = (a: Known, b: Known) => a.name.localeCompare(b.name);
    return [...seen.sort(byName), ...rest.sort(byName)];
  }, [data, more]);
  const names = useMemo(() => new Map(all.map((p) => [p.path.toLowerCase(), p.name])), [all]);
  return { all, loading: more === null || data === null, nameOf: (path) => names.get(path.toLowerCase()) ?? fileName(path) };
}
