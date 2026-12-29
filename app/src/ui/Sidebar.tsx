import { ChevronDown } from "lucide-react";
import { useWorld } from "../lib/service";
import type { Page, Shell } from "../lib/shell";
import { PAGES } from "../lib/shell";
import { describe, describeIcon } from "../lib/words";
import { Icon, Mark } from "./icons";
import { modeCommands } from "./TitleBar";

/** The state in words. A click offers the modes. */
export function ModeButton({ menu, below = false }: { menu: Shell["menu"]; below?: boolean }) {
  const { status, link } = useWorld();
  return (
    <button
      type="button"
      disabled={!status}
      aria-haspopup="menu"
      title="Change the mode"
      onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        menu("Mode", below ? { x: r.right, y: r.bottom, right: true } : { x: r.left, y: r.top - 8, up: true }, modeCommands(status));
      }}
      className={`flex min-w-0 items-center gap-2.5 rounded text-left enabled:hover:bg-hover ${below ? "h-8 px-2" : "min-h-10 w-full px-3 py-1.5 max-[60rem]:justify-center max-[60rem]:px-0"}`}
    >
      {link.state !== "connecting" && <Icon name={describeIcon(status)} size={16} className={status?.protecting ? "text-accent" : status ? "text-quiet" : "text-blocked"} />}
      <span className={`min-w-0 flex-1 ${below ? "truncate" : "max-[60rem]:sr-only"}`}>{link.state === "connecting" ? "Connecting" : describe(status)}</span>
      {status && <ChevronDown size={14} aria-hidden className={`shrink-0 text-quiet ${below ? "" : "rotate-180 max-[60rem]:hidden"}`} />}
    </button>
  );
}

/** Pages on the left, the state at the bottom. Only icons in a small window. */
export function Sidebar({ page, onPage, menu }: { page: Page; onPage: (p: Page) => void; menu: Shell["menu"] }) {
  const { status } = useWorld();
  return (
    <aside className="flex w-54 shrink-0 flex-col border-r border-line bg-side max-[60rem]:w-14">
      <div data-tauri-drag-region className="flex h-14 shrink-0 items-center gap-2.5 px-5 text-lg font-semibold max-[60rem]:justify-center max-[60rem]:px-0">
        <Mark className="pointer-events-none h-4.5" />
        <span className="pointer-events-none max-[60rem]:hidden">Sluice</span>
      </div>
      <nav aria-label="Pages" className="flex flex-col gap-0.5 px-2">
        {PAGES.map((p) => {
          const here = p.id === page;
          const waiting = p.id === "programs" ? (status?.waiting ?? 0) : 0;
          return (
            <button
              key={p.id}
              type="button"
              aria-current={here ? "page" : undefined}
              title={p.name}
              onClick={() => {
                onPage(p.id);
              }}
              className={`relative flex h-9 items-center gap-2.5 rounded px-3 max-[60rem]:justify-center max-[60rem]:px-0 ${here ? "bg-selected font-semibold" : "text-quiet hover:bg-hover hover:text-text"}`}
            >
              <Icon name={p.icon} size={16} className={here ? "text-accent" : ""} />
              <span className="max-[60rem]:sr-only">{p.name}</span>
              {waiting > 0 && (
                <span aria-hidden className="numbers ml-auto text-sm font-semibold text-blocked max-[60rem]:absolute max-[60rem]:top-0.5 max-[60rem]:right-1.5">
                  {waiting}
                </span>
              )}
            </button>
          );
        })}
      </nav>
      <div data-tauri-drag-region className="min-h-4 flex-1" />
      <div className="border-t border-line p-2">
        <ModeButton menu={menu} />
      </div>
    </aside>
  );
}
