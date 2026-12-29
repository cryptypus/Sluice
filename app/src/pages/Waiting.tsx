import { ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";
import { change } from "../lib/actions";
import { useData, useWorld } from "../lib/service";
import { directionIcon, endpoint, protocol, signer } from "../lib/words";
import type { Answer } from "../types/Answer";
import type { Attempt } from "../types/Attempt";
import type { Waiting } from "../types/Waiting";
import { Button, Empty } from "../ui/controls";
import type { IconName } from "../ui/icons";
import { Icon } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";

/** All with the same weight. The first one is what happens anyway. */
const ANSWERS: { id: Answer; name: string; icon: IconName }[] = [
  { id: "keep_blocking", name: "Keep blocking", icon: "block" },
  { id: "allow_once", name: "Allow once", icon: "once" },
  { id: "allow_hour", name: "Allow for 1 hour", icon: "hour" },
  { id: "allow_always", name: "Always allow", icon: "allow" },
];

export function wants(a: Attempt | undefined): string {
  if (!a) return "It was blocked before it could connect.";
  // The name is only a hint, so the address always stands beside it.
  const place =
    a.direction === "in" ? `accept a connection on port ${a.port} from ${a.host ? `${a.host} (${a.remote})` : a.remote}` : `connect to ${a.host ? `${a.host} (${endpoint(a.remote, a.port)})` : endpoint(a.remote, a.port)}`;
  return `Wants to ${place}.`;
}

export function WaitingCard({ waiting: w, autoFocus = false }: { waiting: Waiting; autoFocus?: boolean }) {
  const [details, setDetails] = useState(false);
  const [busy, setBusy] = useState(false);
  const { status } = useWorld();
  const answer = async (a: Answer) => {
    setBusy(true);
    await change({ cmd: "answer", args: { program: w.program, answer: a } });
    setBusy(false);
  };
  const Chevron = details ? ChevronDown : ChevronRight;
  return (
    <div className="flex flex-col gap-3">
      <div className="flex gap-2">
        <Icon name={directionIcon(w.attempts[0]?.direction ?? "out")} className="mt-0.75 text-quiet" />
        <p className="selectable min-w-0 break-words">
          {wants(w.attempts[0])} {w.attempts.length > 1 && `Tried ${w.attempts.length} addresses.`}
        </p>
      </div>
      {w.signer_before ? (
        <div className="flex gap-2">
          <Icon name="changes" className="mt-0.75 text-quiet" />
          <p>
            Its file has changed. The signer was {signer(w.signer_before)} and is now: {signer(w.signature)}.
          </p>
        </div>
      ) : (
        <div className="flex gap-2">
          <Icon name={w.signature.kind === "valid" ? "signed" : "file"} className="mt-0.75 text-quiet" />
          <p>Signer: {signer(w.signature)}</p>
        </div>
      )}
      <button
        type="button"
        aria-expanded={details}
        className="flex items-center gap-1 self-start rounded text-quiet hover:text-text"
        onClick={() => {
          setDetails(!details);
        }}
      >
        <Chevron size={14} aria-hidden />
        Details
      </button>
      {details && (
        <dl className="selectable grid grid-cols-[5rem_minmax(0,1fr)] gap-x-3 gap-y-1">
          <dt className="text-quiet">File</dt>
          <dd className="font-mono text-sm break-all">{w.path}</dd>
          <dt className="text-quiet">Started by</dt>
          <dd>{w.parent ?? "Not known"}</dd>
          <dt className="text-quiet">Blocked</dt>
          <dd>
            <ul className="max-h-32 overflow-y-auto">
              {w.attempts.map((a) => (
                <li key={`${a.direction}${a.remote}${a.port}${a.protocol}`} className="break-all">
                  {a.host && `${a.host} `}
                  <span className="font-mono text-sm">{endpoint(a.remote, a.port)}</span> {protocol(a.protocol)}
                  {a.direction === "in" && ", incoming"}
                  {a.count > 1 && `, ${a.count} times`}
                </li>
              ))}
            </ul>
          </dd>
        </dl>
      )}
      {status && !status.may_edit && <p className="text-quiet">Windows will ask for an administrator, because rules apply to every user of this PC.</p>}
      <div className="grid grid-cols-2 gap-2">
        {ANSWERS.map((a, i) => (
          <Button key={a.id} icon={a.icon} disabled={busy} autoFocus={autoFocus && i === 0} onClick={() => void answer(a.id)}>
            {a.name}
          </Button>
        ))}
      </div>
      <p className="text-quiet">This attempt was blocked. If you allow the program, it has to try again.</p>
    </div>
  );
}

/** One program is shown at once. More become a list that opens one by one. */
export function WaitingList({ only }: { only?: Waiting[] }) {
  const { data } = useData("waiting", { cmd: "waiting", args: {} }, ["waiting"], only !== undefined);
  const all = only ?? data;
  const [open, setOpen] = useState<number | null>(null);
  if (!all) return null;
  if (all.length === 0) return <Empty icon="done">No program waits for an answer.</Empty>;
  const single = all.length === 1 ? all[0] : undefined;
  return (
    <ul className="flex flex-col">
      {all.map((w) => {
        const shown = single !== undefined || open === w.program;
        const name = (
          <>
            <ProgramIcon path={w.path} large={single !== undefined} />
            <span className={`min-w-0 truncate ${single ? "text-lg font-semibold" : ""}`}>{w.name}</span>
          </>
        );
        return (
          <li key={w.program} className={single ? "" : "border-b border-line/50 last:border-0"}>
            {single ? (
              <h2 className="flex items-center gap-3 pb-3">{name}</h2>
            ) : (
              <button
                type="button"
                aria-expanded={shown}
                className="flex h-(--row) w-full items-center gap-3 rounded px-1 text-left hover:bg-hover"
                onClick={() => {
                  setOpen(shown ? null : w.program);
                }}
              >
                {name}
                <span className="ml-auto shrink-0 text-quiet">{w.attempts[0] ? (w.attempts[0].host ?? endpoint(w.attempts[0].remote, w.attempts[0].port)) : ""}</span>
              </button>
            )}
            {shown && (
              <div className={single ? "" : "px-1 pt-1 pb-4"}>
                <WaitingCard waiting={w} />
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
