import { createContext, useContext } from "react";
import type { ProgramRow } from "../types/ProgramRow";
import type { Rule } from "../types/Rule";
import type { Command } from "./commands";
import type { Anchor } from "../ui/Menu";

export const PAGES = [
  { id: "overview", name: "Overview", icon: "overview" },
  { id: "programs", name: "Programs", icon: "programs" },
  { id: "activity", name: "Activity", icon: "activity" },
  { id: "rules", name: "Rules", icon: "rules" },
  { id: "settings", name: "Settings", icon: "settings" },
] as const;
export type Page = (typeof PAGES)[number]["id"];

export type Sheet =
  | { kind: "rule"; rule: Partial<Rule> }
  | { kind: "simulate"; program?: string }
  | { kind: "note"; program: ProgramRow }
  | { kind: "group"; programs: ProgramRow[] }
  | { kind: "forget"; programs: ProgramRow[] }
  | { kind: "setup" }
  | { kind: "waiting" }
  | { kind: "shortcuts" };

/** A time that the history is limited to. */
export interface Period {
  from: number;
  to: number;
}

/** What pages can ask of the window around them. */
export interface Shell {
  page: Page;
  search: string;
  period: Period | null;
  go: (page: Page, search?: string, period?: Period | null) => void;
  open: (sheet: Sheet) => void;
  menu: (label: string, at: Anchor, commands: Command[]) => void;
  /** Commands of the page that is open. They join shortcuts and the palette. */
  setPageCommands: (commands: Command[]) => void;
}

export const ShellContext = createContext<Shell | null>(null);

export function useShell(): Shell {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("There is no window around this page.");
  return shell;
}
