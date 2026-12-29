import { Copy, MoreHorizontal, X } from "lucide-react";
import type { ReactNode } from "react";
import { useMemo } from "react";
import { change } from "../lib/actions";
import { copy, programCommands, setAccess } from "../lib/program-commands";
import { useData, useWorld } from "../lib/service";
import { useShell } from "../lib/shell";
import { ACTION, bytes, day, directionIcon, endpoint, full, lifetime, moment, period, place, protocol, short, why } from "../lib/words";
import type { Action } from "../types/Action";
import type { Direction } from "../types/Direction";
import type { ProgramRow } from "../types/ProgramRow";
import type { Rule } from "../types/Rule";
import { slots, total } from "../lib/charts";
import { placeText, whenText } from "../lib/rules";
import { useSummary } from "../lib/live";
import { Columns, DATA, Legend, Ranking } from "../ui/charts";
import { Button, Choices, IconButton } from "../ui/controls";
import type { IconName } from "../ui/icons";
import { Icon, Labelled } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";
import { Signer } from "../ui/Signer";
import { Strip } from "../ui/Strip";

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 border-t border-line px-4 py-3">
      <h3 className="font-semibold">{title}</h3>
      {children}
    </section>
  );
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-quiet">{name}</dt>
      <dd className="selectable min-w-0 break-words">{children}</dd>
    </>
  );
}

const ORIGIN: Record<Rule["origin"], string> = {
  user: "You set this",
  popup: "Your answer to a question",
  import: "From an imported file",
  signer_changed: "The signer of the file changed",
};

/** What a rule covers besides its program, in words. */
export function ruleScope(r: Rule): string {
  const parts = [r.direction === "out" ? "Outgoing" : r.direction === "in" ? "Incoming" : "Both directions"];
  if (r.remote) parts.push(placeText(r.remote));
  if (r.port) parts.push(`${/[,-]/.test(r.port) ? "ports" : "port"} ${r.port}`);
  if (r.protocol) parts.push(r.protocol.toUpperCase());
  const when = { times: [...(r.schedule ? [r.schedule] : []), ...(r.more_times ?? [])], limit: r.limit ?? null };
  if (when.times.length || when.limit) parts.push(whenText(when));
  return parts.join(", ");
}

export const ACTION_ICON: Record<Action, IconName> = { allow: "allow", block: "block", ask: "ask" };

/** What the program did in the last 30 days. Nothing if it did nothing. */
function Month({ program }: { program: number }) {
  const shell = useShell();
  const data = useSummary("30", program);
  const all = useMemo(() => slots(data?.steps ?? [], "30"), [data]);
  const [received, sent] = [total(all, "received"), total(all, "sent")];
  const addresses = data?.addresses.slice(0, 5) ?? [];
  return (
    <>
      {received + sent > 0 && (
        <Part title="Data use in 30 days">
          <div className="flex items-baseline justify-between gap-3">
            <p>
              {bytes(received)} received, {bytes(sent)} sent
            </p>
            <Legend series={DATA} />
          </div>
          <Columns label="Data use per day" bare height={64} series={DATA} format={bytes} columns={all.map((s) => ({ key: s.from, short: day(s.from), long: period(s.from, s.to), values: [s.received, s.sent] }))} />
        </Part>
      )}
      {addresses.length > 0 && (
        <Part title="Contacted most in 30 days">
          <Ranking
            tone="allowed"
            empty=""
            rows={addresses.map((a) => ({
              key: a.remote,
              name: place(a.remote, a.host),
              hint: a.host ? `${a.host}, ${a.remote}` : a.remote,
              value: a.allowed + a.blocked,
              text: a.allowed ? short(a.allowed) : `${short(a.blocked)} blocked`,
              open: () => {
                shell.go("activity", a.remote);
              },
            }))}
          />
        </Part>
      )}
    </>
  );
}

type Pick = Action | "mode";

export function ProgramDetails({ row, onClose }: { row: ProgramRow; onClose: () => void }) {
  const shell = useShell();
  const { status } = useWorld();
  const { data } = useData("program", { cmd: "program", args: { id: row.id } }, ["programs", "rules"]);
  const { data: live } = useData("connections", { cmd: "connections", args: {} }, ["activity"]);
  const { data: history } = useData("history", { cmd: "history", args: { program: row.id, allowed: null, text: null, before: null, limit: 12 } }, ["activity"]);
  const open = (live ?? []).filter((c) => c.program === row.id && c.remote !== null);
  const mayEdit = status?.may_edit ?? false;

  const side = (direction: Direction, name: string, value: Action | null) => (
    <div className="flex flex-col gap-1">
      <Labelled icon={directionIcon(direction)} className="text-quiet">
        {name}
      </Labelled>
      <Choices<Pick>
        label={`${name} connections`}
        value={value ?? "mode"}
        choices={[
          { id: "allow", name: "Allow", icon: "allow", disabled: !mayEdit },
          { id: "block", name: "Block", icon: "block", disabled: !mayEdit },
          { id: "ask", name: "Ask", icon: "ask", disabled: !mayEdit },
          { id: "mode", name: "By mode", icon: "none", disabled: !mayEdit },
        ]}
        onChange={(pick) => void setAccess([row], direction, pick === "mode" ? null : pick)}
      />
    </div>
  );

  return (
    <>
      <header className="flex items-start gap-1 py-3 pr-2 pl-4">
        <ProgramIcon path={row.path} large />
        <div className="min-w-0 flex-1 pl-2">
          <h2 className="truncate text-lg font-semibold">{row.name}</h2>
          <p className="selectable font-mono text-sm break-all text-quiet">{row.path}</p>
        </div>
        <IconButton
          name="More actions"
          aria-haspopup="menu"
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            shell.menu("Program", { x: r.right, y: r.bottom, right: true }, programCommands([row], shell, mayEdit));
          }}
        >
          <MoreHorizontal size={16} aria-hidden />
        </IconButton>
        <IconButton name="Close details" onClick={onClose}>
          <X size={16} aria-hidden />
        </IconButton>
      </header>

      <section aria-label="Access" className="flex flex-col gap-2 px-4 pb-3">
        {row.essential ? (
          <p>Windows needs this program for the network, sign-in, updates or time. Sluice never blocks it.</p>
        ) : (
          <>
            {side("out", "Outgoing", row.outgoing)}
            {side("in", "Incoming", row.incoming)}
            {row.ends && <p className="text-quiet">{lifetime(row.ends)}, then the rule from before applies again.</p>}
            {!mayEdit && <p className="text-quiet">Only administrators of this PC can change rules, because they apply to every user.</p>}
          </>
        )}
        <div className="pt-1">
          <Strip strip={row.strip} wide />
          <div className="flex justify-between text-sm text-quiet">
            <span>60 minutes ago</span>
            <span>Now</span>
          </div>
        </div>
      </section>

      <Month program={row.id} />

      <Part title="File">
        <dl className="grid grid-cols-[6rem_minmax(0,1fr)] gap-x-3 gap-y-1">
          <Fact name="Signer">
            <Signer of={row.signature} />
          </Fact>
          {data?.missing && <Fact name="State">The file is missing. Its rules apply again if it comes back.</Fact>}
          {data && data.size > 0 && <Fact name="Size">{bytes(data.size)}</Fact>}
          {data && data.modified > 0 && <Fact name="Changed">{full(data.modified)}</Fact>}
          {data?.sha256 && (
            <Fact name="SHA-256">
              <span className="flex items-start gap-1">
                <span className="min-w-0 font-mono text-sm break-all">{data.sha256}</span>
                <IconButton name="Copy SHA-256" className="size-6" onClick={() => void copy(data.sha256, "SHA-256")}>
                  <Copy size={14} aria-hidden />
                </IconButton>
              </span>
            </Fact>
          )}
          {data && <Fact name="First seen">{full(data.first_seen)}</Fact>}
          <Fact name="Last seen">{full(row.last_seen)}</Fact>
          {row.group && <Fact name="Group">{row.group}</Fact>}
          {row.note && <Fact name="Note">{row.note}</Fact>}
        </dl>
      </Part>

      {data && data.rules.length > 0 && (
        <Part title="Rules">
          <ul className="flex flex-col gap-2">
            {data.rules.map((r) => (
              <li key={r.id} className="flex items-start gap-2">
                <Icon name={ACTION_ICON[r.action]} className={`mt-0.75 ${r.action === "allow" ? "text-quiet" : "text-blocked"}`} />
                <div className="min-w-0 flex-1">
                  <p>
                    <span className={r.action === "allow" ? "" : "text-blocked"}>{ACTION[r.action]}</span>: {r.name && `${r.name}. `}{ruleScope(r)}
                    {!r.enabled && " (switched off)"}
                  </p>
                  <p className="text-quiet">
                    {ORIGIN[r.origin]}, {moment(r.created)}
                    {r.lifetime.kind !== "always" && `. ${lifetime(r.lifetime)}`}
                  </p>
                </div>
                {mayEdit && (
                  <Button className="h-7" icon="delete" onClick={() => void change({ cmd: "delete_rules", args: { ids: [r.id] } })}>
                    Delete rule
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </Part>
      )}

      {open.length > 0 && (
        <Part title="Open connections">
          <ul className="selectable flex flex-col gap-1 font-mono text-sm">
            {open.slice(0, 20).map((c) => (
              <li key={`${c.pid}-${c.local_port}-${c.remote}-${c.remote_port}`} className="break-all">
                {c.host && <span className="font-sans text-base">{c.host} </span>}
                {endpoint(c.remote ?? "", c.remote_port ?? 0)}
              </li>
            ))}
          </ul>
          {open.length > 20 && <p className="text-quiet">And {open.length - 20} more, listed under Activity.</p>}
        </Part>
      )}

      {history && history.length > 0 && (
        <Part title="Recent">
          <ul className="flex flex-col gap-1">
            {history.map((h) => (
              <li key={h.id} className="flex gap-2">
                <Icon name={h.allowed ? directionIcon(h.direction) : "block"} className={`mt-0.75 ${h.allowed ? "text-quiet" : "text-blocked"}`} />
                <span className="numbers w-20 shrink-0 text-quiet">{moment(h.at)}</span>
                <span className="min-w-0 flex-1">
                  {h.allowed ? "Connected" : <span className="text-blocked">Blocked</span>}
                  {h.direction === "in" ? " from " : " to "}
                  {h.host && <span className="selectable">{h.host} </span>}
                  <span className={`selectable font-mono text-sm break-all ${h.host ? "text-quiet" : ""}`}>{endpoint(h.remote, h.port)}</span> {protocol(h.protocol)}
                  {!h.allowed && <span className="text-quiet">, {why(h.why).toLowerCase()}</span>}
                </span>
              </li>
            ))}
          </ul>
        </Part>
      )}
    </>
  );
}
