import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import { useLayoutEffect, useRef } from "react";
import { useMessage } from "../lib/messages";
import { useData } from "../lib/service";
import { IconButton } from "../ui/controls";
import { WaitingList } from "./Waiting";

/** The small window in the corner. Closing it keeps the programs blocked. */
export function Popup() {
  const { data } = useData("waiting", { cmd: "waiting", args: {} }, ["waiting"]);
  const message = useMessage();
  const box = useRef<HTMLDivElement>(null);
  const some = (data?.length ?? 0) > 0;

  useLayoutEffect(() => {
    const el = box.current;
    if (!el || !some) return;
    const observer = new ResizeObserver(() => {
      void invoke("popup_height", { height: Math.ceil(el.getBoundingClientRect().height) });
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, [some]);

  if (!data || !some) return null;
  const close = () => void invoke("popup_close", { programs: data.map((w) => w.program) });
  return (
    <main
      onKeyDown={(e) => {
        if (e.key === "Escape") close();
      }}
      // Scrolls only if the content is taller than the screen.
      className="h-full overflow-y-auto bg-panel"
    >
      <div ref={box} className="border border-line px-4 pt-2 pb-4">
      <header className="flex items-center justify-between pb-2">
        <h1 className="text-quiet">{data.length === 1 ? "A new program was blocked" : `${data.length} new programs were blocked`}</h1>
        <IconButton name="Close and keep blocking" className="-mr-2" onClick={close}>
          <X size={16} aria-hidden />
        </IconButton>
      </header>
      <WaitingList only={data} />
      {message?.failed && (
        <p role="alert" className="pt-3 text-blocked">
          {message.text}
        </p>
      )}
      </div>
    </main>
  );
}
