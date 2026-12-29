import type { Action } from "../types/Action";
import type { Direction } from "../types/Direction";
import type { Lifetime } from "../types/Lifetime";
import type { ProgramRow } from "../types/ProgramRow";
import { change, run } from "./actions";
import type { Command } from "./commands";
import { say } from "./messages";
import type { Shell } from "./shell";

const ALWAYS: Lifetime = { kind: "always" };

export function setAccess(programs: ProgramRow[], direction: Direction | null, action: Action | null, lifetime = ALWAYS) {
  return change({ cmd: "set_access", args: { programs: programs.map((p) => p.id), direction, action, lifetime } });
}

export async function copy(text: string, what: string) {
  await navigator.clipboard.writeText(text);
  say({ text: `Copied the ${what}.` });
}

/** Everything that can be done with the chosen programs. What does not apply is left out. */
export function programCommands(programs: ProgramRow[], shell: Shell, mayEdit = true): Command[] {
  const one = programs.length === 1 ? programs[0] : undefined;
  if (programs.length === 0) return [];
  const what = one ? "program" : `${programs.length} programs`;
  const all = (test: (p: ProgramRow) => boolean) => programs.every(test);
  const both = (action: Action | null) => (p: ProgramRow) => p.outgoing === action && p.incoming === action && !p.ends;
  const free = all((p) => !p.essential);
  const commands: (Command | false)[] = [
    mayEdit && free && !all(both("block")) && { id: "block", icon: "block", title: `Block ${what}`, keys: "Ctrl+B", run: () => void setAccess(programs, null, "block") },
    mayEdit && !all(both("allow")) && { id: "allow", icon: "allow", title: `Allow ${what}`, keys: "Ctrl+Shift+A", run: () => void setAccess(programs, null, "allow") },
    mayEdit && {
      id: "allow-hour",
      icon: "hour",
      title: "Allow for 1 hour",
      run: () => void setAccess(programs, null, "allow", { kind: "until", at: Date.now() + 3_600_000 }),
    },
    mayEdit && free && !all(both("ask")) && { id: "ask", icon: "ask", title: "Block and ask", run: () => void setAccess(programs, null, "ask") },
    mayEdit &&
      programs.some((p) => p.outgoing || p.incoming) && { id: "unset", icon: "unset", title: "Remove rule, let the mode decide", keys: "Delete", run: () => void setAccess(programs, null, null) },
    mayEdit && one !== undefined && { id: "add-rule", icon: "add", title: "Add rule for an address, port or time", starts: true, run: () => { shell.open({ kind: "rule", rule: { program: one.path } }); } },
    one !== undefined && { id: "try", icon: "test", title: "Try out a connection", run: () => { shell.open({ kind: "simulate", program: one.path }); } },
    one !== undefined && { id: "history", icon: "history", title: "Show its connections", run: () => { shell.go("activity", one.name); } },
    mayEdit && one !== undefined && { id: "note", icon: "note", title: one.note ? "Edit note" : "Add note", keys: "F2", starts: true, run: () => { shell.open({ kind: "note", program: one }); } },
    mayEdit && { id: "group", icon: "group", title: "Move to group", run: () => { shell.open({ kind: "group", programs }); } },
    one !== undefined && one.path !== "System" && { id: "reveal", icon: "reveal", title: "Show file in Explorer", starts: true, run: () => void run("show_file", { path: one.path }) },
    one !== undefined && { id: "copy-path", icon: "copy", title: "Copy path", run: () => void copy(one.path, "path") },
    mayEdit &&
      all((p) => !p.outgoing && !p.incoming && !p.more_rules) && { id: "forget", icon: "forget", title: `Remove ${what} from the list`, starts: true, run: () => { shell.open({ kind: "forget", programs }); } },
  ];
  return commands.filter((c): c is Command => c !== false);
}
