import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import { getPrefs, setPrefs } from "../lib/prefs";

const MIN = 300;
const rem = () => parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;

/**
 * A list with a details panel on the right. The line between them can be
 * dragged or moved with the arrow keys. In a small window the panel covers
 * the list.
 */
export function Split({ children, panel, label, onClose }: { children: ReactNode; panel: ReactNode | null; label: string; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [total, setTotal] = useState(1000);
  const [width, setWidth] = useState(getPrefs().detailsWidth);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth) setTotal(el.clientWidth);
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);
  const narrow = total < 46 * rem();
  const max = Math.max(MIN, total - 340);
  const shown = Math.min(Math.max(width, MIN), max);
  const set = (w: number, save: boolean) => {
    const next = Math.min(Math.max(w, MIN), max);
    setWidth(next);
    if (save) setPrefs({ detailsWidth: next });
  };

  return (
    <div
      ref={box}
      className="relative flex min-h-0 min-w-0 flex-1"
      onKeyDown={(e) => {
        if (e.key === "Escape" && panel && !e.defaultPrevented) onClose();
      }}
    >
      <div className={`min-w-0 flex-1 flex-col ${panel && narrow ? "hidden" : "flex"}`}>{children}</div>
      {panel && !narrow && (
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="Width of the details"
          aria-valuenow={Math.round(shown)}
          aria-valuemin={MIN}
          aria-valuemax={Math.round(max)}
          tabIndex={0}
          className="relative w-px shrink-0 cursor-col-resize bg-line before:absolute before:inset-y-0 before:-left-1 before:w-2.5 focus-visible:bg-accent"
          onKeyDown={(e) => {
            const by = { ArrowLeft: 24, ArrowRight: -24 }[e.key];
            if (by) set(shown + by, true);
          }}
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            const right = box.current?.getBoundingClientRect().right;
            if (e.currentTarget.hasPointerCapture(e.pointerId) && right) set(right - e.clientX, false);
          }}
          onPointerUp={() => {
            setPrefs({ detailsWidth: shown });
          }}
        />
      )}
      {panel && (
        <aside aria-label={label} className="flex min-w-0 shrink-0 flex-col overflow-y-auto border-t border-line bg-panel" style={{ width: narrow ? "100%" : shown }}>
          {panel}
        </aside>
      )}
    </div>
  );
}
