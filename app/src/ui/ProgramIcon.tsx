import { memo, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useData } from "../lib/service";
import { Icon } from "./icons";

const cache = new Map<string, Promise<string | null>>();
const ready = new Map<string, string | null>();

function load(path: string): Promise<string | null> {
  let icon = cache.get(path);
  if (!icon) {
    icon = invoke<string | null>("icon", { path }).catch(() => null);
    void icon.then((url) => ready.set(path, url));
    cache.set(path, icon);
  }
  return icon;
}

/** The program's own icon. Decoration only: its name always stands beside it. */
export const ProgramIcon = memo(function ProgramIcon({ path, large = false }: { path: string; large?: boolean }) {
  const [icon, setIcon] = useState({ path, url: ready.get(path) });
  useEffect(() => {
    if (!path) return;
    let current = true;
    void load(path).then((url) => {
      if (current) setIcon({ path, url });
    });
    return () => {
      current = false;
    };
  }, [path]);
  const url = icon.path === path ? icon.url : ready.get(path);
  const size = large ? "size-8" : "size-4";
  if (url) return <img src={url} alt="" className={`${size} shrink-0`} />;
  return <Icon name="program" size={large ? 32 : 16} className="text-quiet" />;
});

/** Where the file of each known program is, for lists that only have its number. */
export function useProgramPaths(): (program: number | null) => string {
  const { data } = useData("programs", { cmd: "programs", args: {} }, ["programs"]);
  const paths = useMemo(() => new Map((data ?? []).map((p) => [p.id, p.path])), [data]);
  return (program) => (program === null ? "" : (paths.get(program) ?? ""));
}

/** A program in a list: its icon and its name. */
export function ProgramName({ path, name, title }: { path: string; name: string; title?: string }) {
  return (
    <span className="flex items-center gap-2.5" title={title}>
      <ProgramIcon path={path} />
      <span className="truncate">{name}</span>
    </span>
  );
}
