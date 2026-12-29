import type { IconName } from "../ui/icons";

/** One action. Menus, shortcuts and the palette all use the same objects. */
export interface Command {
  id: string;
  title: string;
  icon?: IconName;
  /** Such as "Ctrl+Shift+P". */
  keys?: string;
  /** A second line that explains the choice. */
  text?: string;
  /** For a choice out of several: whether it is the current one. */
  checked?: boolean;
  /** Begins a new part of a menu. */
  starts?: boolean;
  run: () => void;
}

/** True if the key event is the one written in `keys`. */
export function matches(e: KeyboardEvent | React.KeyboardEvent, keys: string): boolean {
  const parts = keys.split("+");
  const key = parts.at(-1) ?? "";
  return (
    e.key.toLowerCase() === key.toLowerCase() &&
    e.ctrlKey === parts.includes("Ctrl") &&
    e.shiftKey === parts.includes("Shift") &&
    e.altKey === parts.includes("Alt")
  );
}

export const showKeys = (keys: string) => keys.replace("Delete", "Del");

/** Runs the first command whose shortcut was pressed. */
export function runShortcut(e: KeyboardEvent, commands: Command[]): boolean {
  const command = commands.find((c) => c.keys && matches(e, c.keys));
  // Typing in a field must keep its own meaning of Delete, Ctrl+Z and so on.
  const typing = e.target instanceof HTMLElement && e.target.closest("input:not([type=radio]):not([type=checkbox]), textarea, select");
  if (!command || (typing && !["Ctrl+Shift+P", "Ctrl+F"].includes(command.keys ?? "") && !/^Ctrl\+\d$/.test(command.keys ?? ""))) return false;
  e.preventDefault();
  command.run();
  return true;
}

/** Commands that contain every typed word, best matches first. */
export function searchCommands(commands: Command[], text: string): Command[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const score = (c: Command) => {
    const title = c.title.toLowerCase();
    if (!words.every((w) => title.includes(w))) return -1;
    return words.reduce((sum, w) => sum + (title.startsWith(w) ? 2 : title.includes(` ${w}`) ? 1 : 0), 0);
  };
  return commands
    .map((c) => ({ c, s: score(c) }))
    .filter((x) => x.s >= 0)
    .sort((a, b) => b.s - a.s)
    .map((x) => x.c);
}
