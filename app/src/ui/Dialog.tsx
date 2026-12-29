import { X } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useId, useRef } from "react";
import { Button, IconButton } from "./controls";

/** A dialog on top of the page. The browser keeps the focus inside. */
export function Dialog({ title, onClose, onSubmit, submit, children, aside, wide = false }: { title: string; onClose: () => void; onSubmit?: () => void; submit?: string; children: ReactNode; aside?: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      className={`appear m-auto max-h-[calc(100vh-16px)] w-[calc(100vw-16px)] ${aside ? "max-w-250" : wide ? "max-w-160" : "max-w-120"} rounded-lg border border-line bg-panel text-text backdrop:bg-black/40`}
    >
      <form
        className="flex max-h-[calc(100vh-18px)] flex-col"
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit?.();
        }}
      >
        <header className="flex items-center justify-between py-2 pr-2 pl-4">
          <h2 id={id} className="text-lg font-semibold">
            {title}
          </h2>
          <IconButton name="Close" onClick={onClose}>
            <X size={16} aria-hidden />
          </IconButton>
        </header>
        {aside ? (
          <div className="grid min-h-0 grid-cols-[minmax(0,1fr)_19rem] border-t border-line max-[56rem]:block max-[56rem]:overflow-y-auto">
            <div className="flex min-h-0 flex-col gap-5 overflow-y-auto p-4 max-[56rem]:overflow-visible">{children}</div>
            <aside className="overflow-y-auto border-l border-line bg-bg p-4 max-[56rem]:border-t max-[56rem]:border-l-0">{aside}</aside>
          </div>
        ) : (
          <div className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 pt-2 pb-4">{children}</div>
        )}
        {submit && (
          <footer className="flex justify-end gap-2 border-t border-line p-3">
            <Button onClick={onClose}>Cancel</Button>
            <Button type="submit" primary>
              {submit}
            </Button>
          </footer>
        )}
      </form>
    </dialog>
  );
}
