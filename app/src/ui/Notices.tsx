import { useEffect, useState } from "react";
import { change, run, undo } from "../lib/actions";
import { clearMessage, useMessage } from "../lib/messages";
import { useWorld } from "../lib/service";
import type { Sheet } from "../lib/shell";
import { count, moment } from "../lib/words";
import { Button } from "./controls";
import type { IconName } from "./icons";
import { Icon } from "./icons";

interface Notice {
  icon: IconName;
  buttonIcon?: IconName;
  text: string;
  button?: string;
  act?: () => unknown;
  bad?: boolean;
}

interface ServiceState {
  installed: boolean;
  running: boolean;
  last_error: string | null;
}

/** The most important thing that needs attention, in one line. */
function useNotice(open: (sheet: Sheet) => void): Notice | null {
  const { link, status } = useWorld();
  const [service, setService] = useState<ServiceState | null>(null);
  const lost = link.state === "lost";
  useEffect(() => {
    if (lost) void run<ServiceState>("service_state").then(setService);
  }, [lost]);

  if (link.state === "lost") {
    if (service && !service.installed) return { icon: "problem", text: "Protection is off: the Sluice service is not installed. Run the installer again.", bad: true };
    if (service?.running) return { icon: "problem", buttonIcon: "restart", text: `The app cannot talk to the service. ${link.failure.message}`, button: "Restart service", act: () => run("restart_service"), bad: true };
    const why = service?.last_error ? ` It stopped with this error: ${service.last_error}` : "";
    return { icon: "problem", buttonIcon: "resume", text: `Protection is off: the service is not running, so all programs can connect.${why}`, button: "Start service", act: () => run("restart_service"), bad: true };
  }
  if (!status) return null;
  for (const p of status.problems) {
    switch (p.kind) {
      case "filters":
        return { icon: "problem", buttonIcon: "restart", text: `Protection is off: the filters are not in place. ${p.detail}`, button: "Apply filters again", act: () => change({ cmd: "resume", args: {} }), bad: true };
      case "database":
        return { icon: "problem", text: `The rules were damaged, so Sluice started without any and blocks nothing. The old file is ${p.detail}.`, button: "Block chosen programs again", act: () => change({ cmd: "set_mode", args: { mode: "block_chosen" } }), bad: true };
      case "traffic":
        return { icon: "problem", buttonIcon: "restart", text: `Blocking works, but allowed traffic is not shown. ${p.detail}`, button: "Restart service", act: () => run("restart_service") };
    }
  }
  if (status.paused_until !== null)
    return { icon: "pause", buttonIcon: "resume", text: `Paused until ${moment(status.paused_until)}. All programs can connect.`, button: "End pause", act: () => change({ cmd: "resume", args: {} }) };
  if (status.waiting > 0)
    return {
      icon: "waits",
      text: `${count(status.waiting, "blocked program waits", "blocked programs wait")} for your answer.`,
      button: "Answer",
      act: () => {
        open({ kind: "waiting" });
      },
    };
  if (status.limited_to) return { icon: "test", text: `Test mode: Sluice only looks at programs in ${status.limited_to}.` };
  return null;
}

export function NoticeLine({ open }: { open: (sheet: Sheet) => void }) {
  const notice = useNotice(open);
  const [busy, setBusy] = useState(false);
  if (!notice) return null;
  return (
    <div role="status" className={`mx-5 mb-2 flex min-h-10 shrink-0 items-center gap-3 rounded border bg-panel py-1 pr-1.5 pl-3 max-[34rem]:mx-3 ${notice.bad ? "border-blocked" : "border-line"}`}>
      <Icon name={notice.icon} size={16} className={notice.bad ? "text-blocked" : "text-quiet"} />
      <p className="line-clamp-2 min-w-0 flex-1" title={notice.text}>
        {notice.bad && <span className="font-semibold text-blocked">Problem: </span>}
        {notice.text}
      </p>
      {notice.button && (
        <Button
          className="h-7"
          icon={notice.buttonIcon}
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void Promise.resolve(notice.act?.()).finally(() => {
              setBusy(false);
            });
          }}
        >
          {notice.button}
        </Button>
      )}
    </div>
  );
}

/** What just happened, with undo if it can be taken back. */
export function MessageLine() {
  const message = useMessage();
  return (
    <div role="status" aria-live="polite" className="pointer-events-none fixed inset-x-0 bottom-4 z-50 flex justify-center px-4">
      {message && (
        <div key={message.id} className="appear pointer-events-auto flex max-w-160 items-center gap-3 rounded-lg border border-line bg-raised py-1.5 pr-1.5 pl-4">
          <Icon name={message.failed ? "problem" : "done"} size={16} className={message.failed ? "text-blocked" : "text-quiet"} />
          <p className="selectable">
            {message.failed && <span className="font-semibold text-blocked">Failed: </span>}
            {message.text}
          </p>
          {message.undo && (
            <Button className="h-7" icon="undo" onClick={() => void undo()}>
              Undo
            </Button>
          )}
          <Button className="h-7" onClick={clearMessage}>
            Close
          </Button>
        </div>
      )}
    </div>
  );
}
