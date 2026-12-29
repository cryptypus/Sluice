import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { getPrefs, setPrefs, usePrefs } from "../lib/prefs";
import { count } from "../lib/words";
import { Button, Empty } from "./controls";
import type { IconName } from "./icons";

export interface Column<T> {
  id: string;
  title: string;
  /** A CSS grid track. */
  width: string;
  /** Numbers stand right. */
  right?: boolean;
  /** Only shown if the list is at least this wide, in rem. */
  from?: number;
  /** What to sort by. Without it, the column cannot be sorted. */
  value?: (row: T) => string | number;
  /** The first click on the column sorts downwards. */
  downFirst?: boolean;
  cell: (row: T) => ReactNode;
}

interface Props<T> {
  /** Name for remembered sorting. */
  id: string;
  label: string;
  rows: T[];
  columns: Column<T>[];
  rowKey: (row: T) => number | string;
  sort: { by: string; down: boolean } | null;
  selected?: ReadonlySet<number | string>;
  onSelect?: (keys: Set<number | string>, last: T | null) => void;
  /** Enter or double click. */
  onOpen?: (row: T) => void;
  onMenu?: (row: T, at: { x: number; y: number }) => void;
  empty: ReactNode;
  emptyIcon?: IconName;
  /** When this changes, the user asked for another view: sort anew. */
  view?: string;
}

const compare = (a: string | number, b: string | number) =>
  typeof a === "number" && typeof b === "number" ? a - b : String(a).localeCompare(String(b), undefined, { sensitivity: "base", numeric: true });

const rem = () => parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;

export function List<T>({ id, label, rows, columns, rowKey, sort: fallback, selected, onSelect, onOpen, onMenu, empty, emptyIcon, view = "" }: Props<T>) {
  const prefs = usePrefs();
  const sort = prefs.sort[id] ?? fallback;
  const scroller = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(80);
  const [reading, setReading] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const [active, setActive] = useState<number | string | null>(null);
  const anchor = useRef<number | string | null>(null);
  const domId = useId();

  // ---- order ----------------------------------------------------------
  // While the user reads, rows keep their places. What is new waits.
  const order = useRef<{ view: string; keys: (number | string)[] }>({ view: "", keys: [] });
  const [resort, setResort] = useState(0);
  const wantedView = `${view}|${sort?.by}|${sort?.down}|${resort}`;
  const frozen = (reading || scrolled) && order.current.view === wantedView && order.current.keys.length > 0;
  const { shown, fresh } = useMemo(() => {
    if (frozen) {
      const byKey = new Map(rows.map((r) => [rowKey(r), r]));
      const kept = order.current.keys.flatMap((k) => byKey.get(k) ?? []);
      return { shown: kept, fresh: rows.length - kept.length };
    }
    const value = columns.find((c) => c.id === sort?.by)?.value;
    const sorted = value ? [...rows].sort((a, b) => compare(value(a), value(b)) * (sort?.down ? -1 : 1)) : rows;
    return { shown: sorted, fresh: 0 };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- columns and rowKey are rebuilt on each render but never change their meaning
  }, [rows, frozen, wantedView]);
  useEffect(() => {
    order.current = { view: wantedView, keys: shown.map(rowKey) };
  });

  const columnsShown = columns.filter((c) => !c.from || width >= c.from);
  const template = columnsShown.map((c) => c.width).join(" ");
  const rowHeight = rem() * (prefs.density === "compact" ? 1.75 : 2.25);
  const virtual = useVirtualizer({
    count: shown.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => rowHeight,
    overscan: 12,
    // Without a layout, as in tests, show the first rows.
    initialRect: { width: 800, height: 600 },
  });
  useLayoutEffect(() => {
    virtual.measure();
  }, [rowHeight, virtual]);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth) setWidth(el.clientWidth / rem());
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);

  // ---- selection ------------------------------------------------------
  const position = active === null ? -1 : shown.findIndex((r) => rowKey(r) === active);
  const select = (index: number, how: { range?: boolean; toggle?: boolean } = {}) => {
    const row = shown[index];
    if (!row) return;
    const key = rowKey(row);
    setActive(key);
    virtual.scrollToIndex(index);
    if (!onSelect) return;
    if (how.range && anchor.current !== null) {
      const from = shown.findIndex((r) => rowKey(r) === anchor.current);
      const [a, b] = from < index ? [from, index] : [index, from];
      onSelect(new Set(shown.slice(Math.max(a, 0), b + 1).map(rowKey)), row);
      return;
    }
    anchor.current = key;
    if (how.toggle) {
      const next = new Set(selected);
      if (!next.delete(key)) next.add(key);
      onSelect(next, row);
    } else onSelect(new Set([key]), row);
  };

  const keyDown = (e: React.KeyboardEvent) => {
    if (e.target !== e.currentTarget) return;
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 400) / rowHeight) - 2);
    const to = {
      ArrowDown: position + 1,
      ArrowUp: position - 1,
      PageDown: position + page,
      PageUp: position - page,
      Home: 0,
      End: shown.length - 1,
    }[e.key];
    const row = shown[position];
    if (to !== undefined) select(Math.max(0, Math.min(shown.length - 1, to)), { range: e.shiftKey });
    else if (e.key === "Enter" && row) onOpen?.(row);
    else if (e.key === " " && position >= 0) select(position, { toggle: true });
    else if (e.key === "a" && e.ctrlKey && onSelect) onSelect(new Set(shown.map(rowKey)), row ?? null);
    else if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && row && onMenu) {
      const r = document.getElementById(`${domId}-${position}`)?.getBoundingClientRect();
      onMenu(row, { x: (r?.left ?? 0) + 40, y: r?.bottom ?? 0 });
    } else return;
    e.preventDefault();
  };

  const setSort = (c: Column<T>) => {
    const down = sort?.by === c.id ? !sort.down : (c.downFirst ?? false);
    setPrefs({ sort: { ...getPrefs().sort, [id]: { by: c.id, down } } });
  };

  return (
    <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        ref={scroller}
        role="grid"
        aria-label={label}
        aria-rowcount={shown.length + 1}
        aria-multiselectable={onSelect ? true : undefined}
        aria-activedescendant={position >= 0 ? `${domId}-${position}` : undefined}
        tabIndex={0}
        onKeyDown={keyDown}
        onPointerEnter={() => {
          setReading(true);
        }}
        onPointerLeave={() => {
          setReading(false);
        }}
        onScroll={(e) => {
          setScrolled(e.currentTarget.scrollTop > rowHeight / 2);
        }}
        onFocus={(e) => {
          if (e.target === e.currentTarget && position < 0 && shown[0]) setActive(rowKey(shown[0]));
        }}
        className="group min-h-0 flex-1 overflow-auto"
      >
        <div role="row" aria-rowindex={1} className="sticky top-0 z-10 grid h-8 items-center gap-4 border-b border-line bg-bg px-5 text-sm text-quiet" style={{ gridTemplateColumns: template }}>
          {columnsShown.map((c) => {
            const by = sort?.by === c.id;
            const Arrow = sort?.down ? ArrowDown : ArrowUp;
            return (
              <div key={c.id} role="columnheader" aria-sort={by ? (sort.down ? "descending" : "ascending") : undefined} className={`flex min-w-0 ${c.right ? "justify-end" : ""}`}>
                {c.value ? (
                  <button
                    type="button"
                    className={`flex min-w-0 items-center gap-1 rounded hover:text-text ${by ? "text-text" : ""}`}
                    onClick={() => {
                      setSort(c);
                    }}
                  >
                    <span className="truncate">{c.title}</span>
                    {by && <Arrow size={12} aria-hidden className="shrink-0" />}
                  </button>
                ) : (
                  <span className="truncate">{c.title}</span>
                )}
              </div>
            );
          })}
        </div>
        {shown.length === 0 && (
          <div role="row">
            <div role="gridcell">
              <Empty icon={emptyIcon}>{empty}</Empty>
            </div>
          </div>
        )}
        <div role="rowgroup" className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map((v) => {
            const row = shown[v.index];
            if (!row) return null;
            const key = rowKey(row);
            const isSelected = selected?.has(key) ?? false;
            return (
              <div
                key={key}
                id={`${domId}-${v.index}`}
                role="row"
                aria-rowindex={v.index + 2}
                aria-selected={onSelect ? isSelected : undefined}
                className={`absolute inset-x-0 grid items-center gap-4 border-b border-line/40 px-5 ${isSelected ? "bg-selected" : "hover:bg-hover"} ${
                  key === active ? "group-focus-visible:outline-2 group-focus-visible:-outline-offset-2 group-focus-visible:outline-accent" : ""
                }`}
                style={{ height: rowHeight, transform: `translateY(${v.start}px)`, gridTemplateColumns: template }}
                onMouseDown={(e) => {
                  if (e.button === 0) select(v.index, { range: e.shiftKey, toggle: e.ctrlKey });
                }}
                onDoubleClick={() => onOpen?.(row)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  if (!isSelected) select(v.index);
                  onMenu?.(row, { x: e.clientX, y: e.clientY });
                }}
              >
                {columnsShown.map((c) => (
                  <div key={c.id} role="gridcell" className={`min-w-0 truncate ${c.right ? "numbers text-right" : ""}`}>
                    {c.cell(row)}
                  </div>
                ))}
              </div>
            );
          })}
        </div>
      </div>
      {fresh > 0 && (
        <div className="absolute inset-x-0 bottom-3 flex justify-center">
          <Button
            onClick={() => {
              scroller.current?.scrollTo({ top: 0 });
              setResort((n) => n + 1);
            }}
          >
            Show {count(fresh, "new row")}
          </Button>
        </div>
      )}
    </div>
  );
}
