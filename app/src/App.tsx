import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { undo } from "./lib/actions";
import type { Command } from "./lib/commands";
import { runShortcut } from "./lib/commands";
import { useFilter, useMedia, usePrefs, setPrefs } from "./lib/prefs";
import { useWorld } from "./lib/service";
import type { Page, Period, Sheet, Shell } from "./lib/shell";
import { PAGES, ShellContext } from "./lib/shell";
import { Activity } from "./pages/Activity";
import { Overview } from "./pages/Overview";
import { Programs } from "./pages/Programs";
import { Rules } from "./pages/Rules";
import { Settings } from "./pages/Settings";
import { Setup } from "./pages/Setup";
import { Sheets } from "./pages/Sheets";
import { Boundary } from "./ui/Boundary";
import type { Anchor } from "./ui/Menu";
import { Menu } from "./ui/Menu";
import { MessageLine, NoticeLine } from "./ui/Notices";
import { Palette } from "./ui/Palette";
import { Sidebar } from "./ui/Sidebar";
import { modeCommands, TitleBar } from "./ui/TitleBar";

const VIEWS: Record<Page, () => React.ReactNode> = { overview: Overview, programs: Programs, activity: Activity, rules: Rules, settings: Settings };

export function App() {
  const [stored, setPage] = useFilter<Page>("page", "overview");
  const page = PAGES.some((p) => p.id === stored) ? stored : "overview";
  const [search, setSearch] = useState("");
  const [period, setPeriod] = useState<Period | null>(null);
  const narrow = useMedia("(max-width: 34rem)");
  const [sheet, setSheet] = useState<Sheet | null>(null);
  const [palette, setPalette] = useState(false);
  const [menu, setMenu] = useState<{ label: string; at: Anchor; commands: Command[] } | null>(null);
  const [pageCommands, setPageCommands] = useState<Command[]>([]);
  const searchBox = useRef<HTMLInputElement>(null);
  const { status } = useWorld();
  const { density } = usePrefs();

  const go = useCallback(
    (to: Page, text = "", time: Period | null = null) => {
      setPageCommands([]);
      setSearch(text);
      setPeriod(time);
      if (to === "activity" && (text || time)) setPrefsView();
      setPage(to);
    },
    [setPage],
  );
  const shell = useMemo<Shell>(
    () => ({
      page,
      search,
      period,
      go,
      open: setSheet,
      menu: (label, at, commands) => {
        setMenu({ label, at, commands });
      },
      setPageCommands,
    }),
    [page, search, period, go],
  );

  const commands = useMemo<Command[]>(() => {
    const all: Command[] = [...pageCommands];
    if (status?.waiting) all.push({ id: "answer", icon: "ask", title: "Answer waiting programs", run: () => { setSheet({ kind: "waiting" }); } });
    if (status?.may_edit) {
      if (status.undo) all.push({ id: "undo", icon: "undo", title: `Undo: ${status.undo}`, keys: "Ctrl+Z", run: () => void undo() });
      all.push({ id: "add-rule-any", icon: "add", title: "Add rule", keys: "Ctrl+N", run: () => { setSheet({ kind: "rule", rule: {} }); } });
    }
    if (status) all.push({ id: "simulate", icon: "test", title: "Try out a connection", run: () => { setSheet({ kind: "simulate" }); } });
    all.push(
      ...modeCommands(status)
        .filter((c) => !c.checked)
        .map((c) => (c.id.startsWith("mode-") ? { ...c, title: `Mode: ${c.title}` } : c)),
    );
    all.push(
      ...PAGES.map((p, i) => ({ id: `go-${p.id}`, icon: p.icon, title: `Go to ${p.name}`, keys: `Ctrl+${i + 1}`, run: () => { go(p.id); } })),
      { id: "search", icon: "search", title: "Search this page", keys: "Ctrl+F", run: () => searchBox.current?.focus() },
      { id: "palette", icon: "keyboard", title: "Find a command", keys: "Ctrl+Shift+P", run: () => { setPalette(true); } },
      { id: "density", icon: "density", title: density === "compact" ? "Use normal rows" : "Use compact rows", run: () => { setPrefs({ density: density === "compact" ? "normal" : "compact" }); } },
      { id: "shortcuts", icon: "keyboard", title: "Show keyboard shortcuts", run: () => { setSheet({ kind: "shortcuts" }); } },
    );
    return all;
  }, [pageCommands, status, go, density]);

  // Shown until somebody who may change things has been through it.
  const setup = sheet?.kind === "setup" || (status !== null && !status.setup_done && status.may_edit);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // A dialog or menu handles its own keys.
      if (!e.defaultPrevented && !sheet && !setup && !menu && !document.querySelector("dialog[open]")) runShortcut(e, commands);
    };
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("keydown", key);
    };
  }, [commands, sheet, setup, menu]);

  const closeMenu = useCallback(() => {
    setMenu(null);
  }, []);
  const View = VIEWS[page];
  return (
    <ShellContext value={shell}>
      <div
        className="flex h-full border border-line"
        onContextMenu={(e) => {
          // Lists have their own menu. Text fields keep the one of Windows.
          if (!(e.target as HTMLElement).closest("input, textarea, .selectable")) e.preventDefault();
        }}
      >
        {!narrow && !setup && <Sidebar page={page} onPage={go} menu={shell.menu} />}
        <div className="flex min-w-0 flex-1 flex-col">
          <TitleBar page={page} setup={setup} narrow={narrow} onPage={go} search={search} onSearch={setSearch} searchBox={searchBox} menu={shell.menu} />
          <NoticeLine open={setSheet} />
          <main className="flex min-h-0 flex-1 flex-col">
            <Boundary key={setup ? "setup" : page} name={setup ? "The setup" : (PAGES.find((p) => p.id === page)?.name ?? "")}>
              {setup ? (
                <Setup
                  onClose={() => {
                    setSheet(null);
                  }}
                />
              ) : (
                <View />
              )}
            </Boundary>
          </main>
        </div>
      </div>
      {sheet && (
        <Boundary name="This dialog">
          <Sheets
            sheet={sheet}
            commands={commands}
            onClose={() => {
              setSheet(null);
            }}
          />
        </Boundary>
      )}
      {menu && <Menu {...menu} onClose={closeMenu} />}
      {palette && (
        <Palette
          commands={commands.filter((c) => c.id !== "palette")}
          onClose={() => {
            setPalette(false);
          }}
        />
      )}
      <MessageLine />
    </ShellContext>
  );
}

/** "Show its connections" means the history, whatever was open before. */
function setPrefsView() {
  const prefs = JSON.parse(localStorage.getItem("prefs") ?? "{}") as { filters?: Record<string, string> };
  setPrefs({ filters: { ...prefs.filters, "activity-view": "history", "history-result": "all" } });
}
