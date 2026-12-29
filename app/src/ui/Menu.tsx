import type { ReactNode } from "react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Command } from "../lib/commands";
import { showKeys } from "../lib/commands";
import { Check } from "lucide-react";
import { Icon } from "./icons";

export interface Anchor {
  x: number;
  y: number;
  /** Align the right edge of the menu with x. */
  right?: boolean;
  /** Open above y instead of below. */
  up?: boolean;
}

/** A menu at a point. Arrow keys, Home, End, Enter and Escape work. */
export function Menu({ at, label, commands, onClose, children }: { at: Anchor; label: string; commands: Command[]; onClose: () => void; children?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  const before = useRef(document.activeElement as HTMLElement | null);

  useLayoutEffect(() => {
    const r = box.current?.getBoundingClientRect();
    if (!r) return;
    const left = at.right ? at.x - r.width : at.x;
    const top = at.up ? at.y - r.height : at.y;
    setPlace({
      left: Math.max(4, Math.min(left, window.innerWidth - r.width - 4)),
      top: Math.max(4, Math.min(top, window.innerHeight - r.height - 4)),
    });
  }, [at]);

  useEffect(() => {
    const previous = before.current;
    return () => previous?.focus();
  }, []);
  // Something that is still hidden cannot take the focus, so wait for the place.
  const visible = place !== null;
  useEffect(() => {
    if (visible) box.current?.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
  }, [visible]);

  useEffect(() => {
    const outside = (e: Event) => {
      if (!box.current?.contains(e.target as Node)) onClose();
    };
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose]);

  const move = (e: React.KeyboardEvent) => {
    const items = [...(box.current?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
    const now = items.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowDown: now + 1, ArrowUp: now - 1, Home: 0, End: items.length - 1 }[e.key];
    if (to !== undefined) items.at(to % items.length)?.focus();
    else if (e.key === "Escape" || e.key === "Tab") onClose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return createPortal(
    <div
      ref={box}
      role="menu"
      aria-label={label}
      onKeyDown={move}
      className="appear fixed z-30 max-h-[calc(100vh-8px)] max-w-[calc(100vw-8px)] min-w-52 overflow-y-auto rounded-lg border border-line bg-raised p-1"
      style={place ?? { visibility: "hidden", left: 0, top: 0 }}
    >
      {children}
      {commands.map((c, i) => (
        <button
          key={c.id}
          type="button"
          role={c.checked === undefined ? "menuitem" : "menuitemradio"}
          aria-checked={c.checked}
          tabIndex={-1}
          onClick={() => {
            onClose();
            c.run();
          }}
          className={`flex w-full items-start gap-3 rounded px-3 py-1.5 text-left hover:bg-hover focus:bg-hover ${c.starts && i ? "mt-1 border-t border-line pt-2" : ""}`}
        >
          {c.icon && (
            <span className={`flex h-5 items-center ${c.checked ? "text-accent" : "text-quiet"}`}>
              <Icon name={c.icon} />
            </span>
          )}
          <span className="min-w-0 flex-1">
            <span className={c.checked ? "font-semibold text-accent" : ""}>{c.title}</span>
            {c.text && <span className="block max-w-72 text-quiet">{c.text}</span>}
          </span>
          {c.checked && <Check size={14} aria-hidden className="mt-0.75 shrink-0 text-accent" />}
          {c.keys && <span className="pl-3 text-quiet">{showKeys(c.keys)}</span>}
        </button>
      ))}
    </div>,
    document.body,
  );
}
