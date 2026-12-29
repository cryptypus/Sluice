import { useMemo, useRef, useState } from "react";
import type { Command } from "../lib/commands";
import { searchCommands } from "../lib/commands";
import { Keys } from "./controls";
import { Icon } from "./icons";

/** Every action, found by typing. */
export function Palette({ commands, onClose }: { commands: Command[]; onClose: () => void }) {
  const [text, setText] = useState("");
  const [at, setAt] = useState(0);
  const before = useRef(document.activeElement as HTMLElement | null);
  const found = useMemo(() => searchCommands(commands, text), [commands, text]);
  const list = useRef<HTMLDivElement>(null);

  const close = () => {
    onClose();
    before.current?.focus();
  };
  const move = (to: number) => {
    const next = found.length ? (to + found.length) % found.length : 0;
    setAt(next);
    list.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };
  const run = (c: Command | undefined) => {
    if (!c) return;
    close();
    c.run();
  };

  return (
    <div className="fixed inset-0 z-40 flex justify-center px-2 pt-12" onPointerDown={close}>
      <div
        role="dialog"
        aria-label="Commands"
        className="appear flex h-fit max-h-[calc(100vh-5rem)] w-full max-w-140 flex-col rounded-lg border border-line bg-raised"
        onPointerDown={(e) => {
          e.stopPropagation();
        }}
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget)) onClose();
        }}
      >
        <div className="flex h-10 shrink-0 items-center gap-3 border-b border-line px-4 text-quiet">
        <Icon name="search" />
        <input
          autoFocus
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-list"
          aria-activedescendant={found[at] ? `palette-${at}` : undefined}
          aria-label="Find a command"
          placeholder="Find a command"
          spellCheck={false}
          className="h-full min-w-0 flex-1 bg-transparent text-text outline-none placeholder:text-quiet"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setAt(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") move(at + 1);
            else if (e.key === "ArrowUp") move(at - 1);
            else if (e.key === "Enter") run(found[at]);
            else if (e.key === "Escape") close();
            else return;
            e.preventDefault();
          }}
        />
        </div>
        <div ref={list} id="palette-list" role="listbox" aria-label="Commands" className="min-h-0 overflow-y-auto p-1">
          {found.map((c, i) => (
            <div
              key={c.id}
              id={`palette-${i}`}
              role="option"
              aria-selected={i === at}
              className={`flex items-center gap-3 rounded px-3 py-1.5 ${i === at ? "bg-selected" : "hover:bg-hover"}`}
              onClick={() => {
                run(c);
              }}
            >
              <span className="flex w-3.5 shrink-0 text-quiet">{c.icon && <Icon name={c.icon} />}</span>
              <span className="min-w-0 flex-1">{c.title}</span>
              {c.keys && <Keys keys={c.keys} />}
            </div>
          ))}
        </div>
        {found.length === 0 && <p className="px-4 pb-3 text-quiet">No command contains these words.</p>}
      </div>
    </div>
  );
}
