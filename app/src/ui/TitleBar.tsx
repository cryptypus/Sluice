import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronDown, Minus, Square, X } from "lucide-react";
import type { RefObject } from "react";
import { change } from "../lib/actions";
import type { Command } from "../lib/commands";
import type { useWorld } from "../lib/service";
import type { Page, Shell } from "../lib/shell";
import { PAGES } from "../lib/shell";
import { MODES } from "../lib/words";
import type { Mode } from "../types/Mode";
import { Icon } from "./icons";
import { ModeButton } from "./Sidebar";

export const setMode = (mode: Mode) => change(mode === "off" ? { cmd: "allow_everything", args: {} } : { cmd: "set_mode", args: { mode } });

/** Modes and pauses, for the mode switch and the palette. */
export function modeCommands(status: ReturnType<typeof useWorld>["status"]): Command[] {
  if (!status) return [];
  const commands: Command[] = MODES.map((m) => ({
    id: `mode-${m.id}`,
    title: m.name,
    icon: m.icon,
    text: m.text,
    checked: status.mode === m.id,
    run: () => void setMode(m.id),
  }));
  if (status.paused_until !== null) commands.push({ id: "resume", icon: "resume", title: "End pause", starts: true, run: () => void change({ cmd: "resume", args: {} }) });
  else if (status.mode !== "off")
    commands.push({ id: "pause", icon: "pause", title: "Pause for 15 minutes", starts: true, run: () => void change({ cmd: "pause", args: { minutes: 15 } }) });
  return commands;
}

/** Pages with something to search. */
const SEARCHED: Page[] = ["programs", "activity", "rules"];

export function TitleBar({ page, setup, narrow, onPage, search, onSearch, searchBox, menu }: { page: Page; setup: boolean; narrow: boolean; onPage: (p: Page) => void; search: string; onSearch: (s: string) => void; searchBox: RefObject<HTMLInputElement | null>; menu: Shell["menu"] }) {
  const window = getCurrentWindow();
  const name = setup ? "Setup" : (PAGES.find((p) => p.id === page)?.name ?? "");
  const windowButton = "flex h-10 w-11 items-center justify-center text-quiet hover:bg-hover hover:text-text max-[34rem]:w-8";
  return (
    <header data-tauri-drag-region className="flex h-14 shrink-0 items-center gap-2 max-[34rem]:h-10">
      <h1 data-tauri-drag-region className={narrow && !setup ? "sr-only" : "pl-5 text-lg font-semibold"}>
        {name}
      </h1>
      {/* At 200 % zoom there is no room for the pages at the side. */}
      {narrow && !setup && (
        <button
          type="button"
          aria-haspopup="menu"
          aria-label={`Page: ${name}`}
          className="flex h-full items-center gap-1 pr-1 pl-3 font-semibold"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            menu("Pages", { x: r.left, y: r.bottom }, PAGES.map((p) => ({ id: p.id, title: p.name, icon: p.icon, checked: p.id === page, run: () => { onPage(p.id); } })));
          }}
        >
          {name}
          <ChevronDown size={14} aria-hidden className="text-quiet" />
        </button>
      )}
      <div data-tauri-drag-region className="flex min-w-2 flex-1 justify-end">
        {SEARCHED.includes(page) && !narrow && !setup && (
          <label className="flex h-8 w-full max-w-72 min-w-0 items-center gap-2 rounded border border-line bg-panel px-2.5 text-quiet focus-within:border-accent">
            <Icon name="search" />
            <input
              ref={searchBox}
              type="search"
              aria-label="Search this page"
              placeholder={`Search ${name.toLowerCase()}`}
              spellCheck={false}
              value={search}
              onChange={(e) => {
                onSearch(e.target.value);
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  onSearch("");
                  e.currentTarget.blur();
                }
              }}
              className="w-full min-w-0 bg-transparent text-text outline-none placeholder:text-quiet"
            />
          </label>
        )}
      </div>
      {narrow && !setup && <ModeButton menu={menu} below />}
      <div className="flex self-start">
        <button type="button" aria-label="Minimize" className={windowButton} onClick={() => void window.minimize()}>
          <Minus size={14} aria-hidden />
        </button>
        <button type="button" aria-label="Maximize or restore" className={windowButton} onClick={() => void window.toggleMaximize()}>
          <Square size={12} aria-hidden />
        </button>
        <button type="button" aria-label="Close window" title="Close window. Protection stays on." className={windowButton} onClick={() => void window.close()}>
          <X size={16} aria-hidden />
        </button>
      </div>
    </header>
  );
}
