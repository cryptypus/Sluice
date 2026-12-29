import type { ReactNode } from "react";
import { X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { change } from "../lib/actions";
import { useSummary } from "../lib/live";
import { usePrograms } from "../lib/programs";
import type { Draft, What, Where } from "../lib/rules";
import { ALWAYS, checkDraft, draftOf, PORTS, rulesOf, sentence, TIMES } from "../lib/rules";
import { asFailure, call, useData } from "../lib/service";
import { bytes, count, place, round, short } from "../lib/words";
import type { Direction } from "../types/Direction";
import type { Finding } from "../types/Finding";
import type { Lifetime } from "../types/Lifetime";
import type { Preview } from "../types/Preview";
import type { Protocol } from "../types/Protocol";
import type { Rule } from "../types/Rule";
import { Button, Choices, Field, IconButton, Select, TextInput } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import type { IconName } from "../ui/icons";
import { Icon } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";
import { ProgramPicker } from "../ui/ProgramPicker";
import { Week, WhenEditor } from "../ui/When";

/** Good beginnings. Each changes only what it is about. */
const STARTS: { name: string; icon: IconName; set: Partial<Draft> }[] = [
  { name: "Block a program", icon: "block", set: { what: "block", everyone: false, where: "any", ports: "", when: ALWAYS } },
  { name: "Keep it off the internet", icon: "address", set: { what: "block", everyone: false, where: "internet", ports: "", when: ALWAYS } },
  { name: "Block at certain times", icon: "hour", set: { what: "block", everyone: false, where: "any", ports: "", when: { times: [...TIMES[1].times], limit: null } } },
  { name: "Limit its data", icon: "usage", set: { what: "block", everyone: false, where: "any", ports: "", when: { times: [], limit: { bytes: 5e9, per: "day" } } } },
  { name: "Allow only some addresses", icon: "allow", set: { what: "only", everyone: false, where: "own", ports: "", when: ALWAYS } },
  { name: "Close a port", icon: "programs", set: { what: "block", everyone: true, where: "any", ports: "3389", direction: "in", when: ALWAYS } },
];

/** Whether the draft is still the kind of rule that this beginning makes. Details such as the amount or the hours may differ. */
function isKind(d: Draft, s: Partial<Draft>): boolean {
  const has = (x: Partial<Draft>) => [Boolean(x.ports?.trim()), Boolean(x.when?.times.length), Boolean(x.when?.limit)].join();
  return d.what === s.what && d.everyone === s.everyone && d.where === s.where && has(d) === has(s);
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-3 border-b border-line pb-5 last:border-0 last:pb-0">
      <h3 className="font-semibold">{title}</h3>
      {children}
    </section>
  );
}

export function RuleBuilder({ start, onClose }: { start: Partial<Rule>; onClose: () => void }) {
  const isNew = !start.id;
  const [draft, setDraft] = useState<Draft>(() => draftOf(start));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { nameOf } = usePrograms();
  const { data: profiles } = useData("profiles", { cmd: "profiles", args: {} }, ["rules"]);
  const set = (change: Partial<Draft>) => {
    setDraft({ ...draft, ...change });
    setError(null);
  };
  const [ownPorts, setOwnPorts] = useState(() => draft.ports !== "" && !PORTS.some((p) => p.ports === draft.ports));
  const portsId = ownPorts ? "own" : (PORTS.find((p) => p.ports === draft.ports)?.id ?? "own");

  const submit = async () => {
    // Mistakes belong next to the form, not in a passing message.
    const bad = checkDraft(draft);
    setError(bad);
    if (bad || busy) return;
    setBusy(true);
    const rules = rulesOf(draft);
    const first = rules[0];
    const saved =
      isNew || !first
        ? await change({ cmd: "save_rules", args: { rules } })
        : await change({ cmd: "save_rule", args: { rule: { ...first, id: start.id ?? 0, enabled: start.enabled ?? true, created: start.created ?? 0, origin: start.origin === "signer_changed" ? "user" : (start.origin ?? "user") } } });
    setBusy(false);
    if (saved) onClose();
  };

  return (
    <Dialog
      title={isNew ? "Add rule" : "Edit rule"}
      submit={isNew ? "Add rule" : "Save rule"}
      onClose={onClose}
      onSubmit={() => void submit()}
      aside={<Effect draft={draft} id={start.id ?? 0} nameOf={nameOf} error={error} />}
    >
      {isNew && !start.program && (
        <div role="group" aria-label="Begin with" className="flex flex-wrap gap-2">
          {STARTS.map((s) => (
            <Button
              key={s.name}
              icon={s.icon}
              aria-pressed={isKind(draft, s.set)}
              className="h-7 aria-pressed:border-accent aria-pressed:bg-selected"
              onClick={() => {
                set({ protocol: "any", direction: "both", ...s.set });
                setOwnPorts(Boolean(s.set.ports));
              }}
            >
              {s.name}
            </Button>
          ))}
        </div>
      )}

      <Section title="What happens">
        <Choices<What>
          label="Action"
          value={draft.what}
          onChange={(what) => {
            set({ what, ...((what === "allow" || what === "only") && { when: { ...draft.when, limit: null } }) });
          }}
          choices={[
            { id: "block", name: "Block", icon: "block" },
            { id: "allow", name: "Allow", icon: "allow" },
            { id: "ask", name: "Block and ask", icon: "ask" },
            ...(isNew ? [{ id: "only" as const, name: "Allow only this", icon: "rules" as const }] : []),
          ]}
        />
        {draft.what === "only" && <p className="text-quiet">Makes two rules for each program: one that allows what you choose below, and one that blocks the rest.</p>}
      </Section>

      <Section title="Which programs">
        <Choices<"some" | "all">
          label="Programs"
          value={draft.everyone ? "all" : "some"}
          onChange={(v) => {
            set({ everyone: v === "all" });
          }}
          choices={[
            { id: "some", name: isNew ? "Chosen programs" : "One program", icon: "program", ...(draft.programs.length > 1 && { count: draft.programs.length }) },
            { id: "all", name: "Every program", icon: "all" },
          ]}
        />
        {!draft.everyone && (
          <>
            {draft.programs.length > 0 && (
              <ul className="flex flex-wrap gap-2">
                {draft.programs.map((p) => (
                  <li key={p} className="flex h-7 max-w-full items-center gap-2 rounded border border-line bg-selected pl-2" title={p}>
                    <ProgramIcon path={p} />
                    <span className="truncate">{nameOf(p)}</span>
                    <IconButton
                      name={`Remove ${nameOf(p)}`}
                      className="size-6"
                      onClick={() => {
                        set({ programs: draft.programs.filter((x) => x !== p) });
                      }}
                    >
                      <X size={12} aria-hidden />
                    </IconButton>
                  </li>
                ))}
              </ul>
            )}
            <ProgramPicker
              single={!isNew}
              className="h-48"
              chosen={draft.programs}
              onChange={(programs) => {
                set({ programs });
              }}
            />
          </>
        )}
      </Section>

      <Section title="Which connections">
        <Choices<Direction | "both">
          label="Direction"
          value={draft.direction}
          onChange={(direction) => {
            set({ direction });
          }}
          choices={[
            { id: "both", name: "Both directions", icon: "both" },
            { id: "out", name: "Outgoing", icon: "out" },
            { id: "in", name: "Incoming", icon: "in" },
          ]}
        />
        <Labelled label="Place">
          <Choices<Where>
            label="Place"
            value={draft.where}
            onChange={(where) => {
              set({ where });
            }}
            choices={[
              { id: "any", name: "Anywhere" },
              { id: "internet", name: "Internet" },
              { id: "local", name: "Local network" },
              { id: "own", name: "Chosen addresses" },
            ]}
          />
        </Labelled>
        {draft.where === "own" && (
          <>
            <Field label="Addresses" hint="Separate several by commas or lines. Also 10.0.0.0/8, ranges such as 10.0.0.1-10.0.0.9, and the words internet and local.">
              {(id) => (
                <textarea
                  id={id}
                  rows={2}
                  spellCheck={false}
                  className="rounded border border-line bg-panel px-3 py-1.5 font-mono text-sm"
                  value={draft.addresses}
                  onChange={(e) => {
                    set({ addresses: e.target.value });
                  }}
                />
              )}
            </Field>
            <Contacted
              programs={draft.programs}
              onAdd={(a) => {
                set({ addresses: draft.addresses.trim() ? `${draft.addresses.trim().replace(/,$/, "")}, ${a}` : a });
              }}
              have={draft.addresses}
            />
          </>
        )}
        <div className="flex flex-wrap items-end gap-3">
          <Labelled label={draft.direction === "in" ? "Ports on this PC" : "Ports"}>
            <Choices
              label="Ports"
              value={portsId}
              onChange={(id) => {
                setOwnPorts(id === "own");
                if (id !== "own") set({ ports: PORTS.find((p) => p.id === id)?.ports ?? "" });
              }}
              choices={[...PORTS.map((p) => ({ id: p.id as string, name: p.name })), { id: "own", name: "Own ports" }]}
            />
          </Labelled>
          <Labelled label="Protocol">
            <Choices<Protocol | "any">
              label="Protocol"
              value={draft.protocol}
              onChange={(protocol) => {
                set({ protocol });
              }}
              choices={[
                { id: "any", name: "Any" },
                { id: "tcp", name: "TCP" },
                { id: "udp", name: "UDP" },
              ]}
            />
          </Labelled>
        </div>
        {portsId === "own" && (
          <Field label="Port numbers" hint="Such as 443, 8080 or 6000-7000. Separate several by commas.">
            {(id) => (
              <TextInput
                id={id}
                className="font-mono text-sm"
                value={draft.ports}
                onChange={(e) => {
                  set({ ports: e.target.value });
                }}
              />
            )}
          </Field>
        )}
      </Section>

      <Section title="When">
        <WhenEditor
          value={draft.when}
          week={false}
          limits={(draft.what === "block" || draft.what === "ask") && !draft.everyone}
          onChange={(when) => {
            set({ when });
          }}
        />
      </Section>

      <Section title="More">
        <div className="flex flex-wrap gap-3">
          <Lasts
            value={draft.lifetime}
            hasProgram={!draft.everyone}
            onChange={(lifetime) => {
              set({ lifetime });
            }}
          />
          {profiles && profiles.length > 0 && (
            <Field label="Profile">
              {(id) => (
                <Select
                  id={id}
                  value={draft.profile ?? 0}
                  onChange={(e) => {
                    set({ profile: Number(e.target.value) || null });
                  }}
                >
                  <option value={0}>Applies always</option>
                  {profiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      Only while {p.name} is active
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          )}
          <Field label="Name, if you like">
            {(id) => (
              <TextInput
                id={id}
                maxLength={80}
                className="w-60"
                value={draft.name}
                onChange={(e) => {
                  set({ name: e.target.value });
                }}
              />
            )}
          </Field>
        </div>
      </Section>
    </Dialog>
  );
}

function Labelled({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <span aria-hidden className="text-quiet">
        {label}
      </span>
      {children}
    </div>
  );
}

const pad = (n: number) => String(n).padStart(2, "0");
/** As the date field of the browser wants it, in local time. */
const forField = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
};

function Lasts({ value, hasProgram, onChange }: { value: Lifetime; hasProgram: boolean; onChange: (l: Lifetime) => void }) {
  return (
    <>
      <Field label="The rule lasts">
        {(id) => (
          <Select
            id={id}
            value={value.kind}
            onChange={(e) => {
              const kind = e.target.value;
              const hours = { hour: 1, day: 24, until: 24 }[kind];
              onChange(hours ? { kind: "until", at: Date.now() + hours * 3_600_000 } : kind === "process" ? { kind } : { kind: "always" });
            }}
          >
            <option value="always">For good</option>
            <option value="hour">For 1 hour</option>
            <option value="day">For 24 hours</option>
            <option value="until">Until a time</option>
            {(hasProgram || value.kind === "process") && <option value="process">Until the program ends</option>}
          </Select>
        )}
      </Field>
      {value.kind === "until" && (
        <Field label="Ends">
          {(id) => (
            <TextInput
              id={id}
              type="datetime-local"
              required
              className="numbers"
              value={forField(value.at)}
              onChange={(e) => {
                const at = new Date(e.target.value).getTime();
                if (at) onChange({ kind: "until", at });
              }}
            />
          )}
        </Field>
      )}
    </>
  );
}

/** Addresses that the first chosen program used lately, to pick from. */
function Contacted({ programs, onAdd, have }: { programs: string[]; onAdd: (address: string) => void; have: string }) {
  const { all } = usePrograms();
  const id = all.find((p) => p.path.toLowerCase() === programs[0]?.toLowerCase())?.id;
  return id ? <ContactedBy key={id} id={id} onAdd={onAdd} have={have} /> : null;
}

function ContactedBy({ id, onAdd, have }: { id: number; onAdd: (address: string) => void; have: string }) {
  const data = useSummary("30", id);
  const list = (data?.addresses ?? []).filter((a) => !have.includes(a.remote)).slice(0, 8);
  if (list.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <span className="text-sm text-quiet">It connected to these. Click to add one.</span>
      <div className="flex flex-wrap gap-1.5">
        {list.map((a) => (
          <Button
            key={a.remote}
            icon="add"
            className="h-7 max-w-full"
            title={a.remote}
            onClick={() => {
              onAdd(a.remote);
            }}
          >
            <span className="truncate">{place(a.remote, a.host)}</span>
          </Button>
        ))}
      </div>
    </div>
  );
}

/** At most this many programs are looked up, to keep typing quick. */
const LOOK_UP = 8;

/** Asks the service what the draft would do, once typing pauses. */
function usePreview(draft: Draft, id: number): { data: Preview | null; failure: string | null } {
  const [result, setResult] = useState<{ data: Preview | null; failure: string | null }>({ data: null, failure: null });
  const ready = checkDraft(draft) === null;
  const key = JSON.stringify(ready ? draft : null);
  useEffect(() => {
    let current = true;
    const draft = JSON.parse(key) as Draft | null;
    if (!draft) {
      setResult({ data: null, failure: null });
      return;
    }
    const timer = setTimeout(() => {
      // Of "allow only this", the first of each pair says what is chosen.
      const rules = rulesOf(draft).filter((_, i) => draft.what !== "only" || i % 2 === 0);
      Promise.all(rules.slice(0, LOOK_UP).map((rule) => call("preview", { cmd: "preview_rule", args: { rule: { ...rule, id } } })))
        .then((all) => {
          if (current) setResult({ data: merged(all), failure: null });
        })
        .catch((e: unknown) => {
          if (current) setResult({ data: null, failure: asFailure(e).message });
        });
    }, 300);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [key, id]);
  return result;
}

function merged(all: Preview[]): Preview | null {
  const [first] = all;
  if (!first || all.length === 1) return first ?? null;
  const sum = (f: (p: Preview) => number) => all.reduce((n, p) => n + f(p), 0);
  const places = new Map(all.flatMap((p) => p.addresses).map((a) => [a.remote, { ...a, allowed: 0, blocked: 0 }]));
  for (const a of all.flatMap((p) => p.addresses)) {
    const x = places.get(a.remote);
    if (x) [x.allowed, x.blocked] = [x.allowed + a.allowed, x.blocked + a.blocked];
  }
  return {
    ...first,
    matched: sum((p) => p.matched),
    of: sum((p) => p.of),
    programs: sum((p) => p.programs),
    addresses: [...places.values()].sort((a, b) => b.allowed + b.blocked - a.allowed - a.blocked).slice(0, 5),
    used: null,
    active: all.some((p) => p.active),
    findings: all.flatMap((p) => p.findings),
  };
}

function findingText(f: Finding, id: number): string {
  switch (f.kind) {
    case "missing":
      return "The file of this program is missing.";
    case "duplicate":
      return `Rule ${f.rule === id ? f.of : f.rule} does the same already.`;
    case "conflict":
      return f.rule === id ? `Rule ${f.wins} says otherwise and would decide.` : `This rule decides instead of rule ${f.rule}.`;
  }
}

/** What the rule means, and what it would have met. */
function Effect({ draft, id, nameOf, error }: { draft: Draft; id: number; nameOf: (path: string) => string; error: string | null }) {
  const { data, failure } = usePreview(draft, id);
  const text = useMemo(() => sentence(draft, nameOf), [draft, nameOf]);
  const problem = error ?? failure;
  const share = data && data.of > 0 ? Math.round((data.matched / data.of) * 100) : 0;
  return (
    <div className="flex flex-col gap-4">
      <h3 className="font-semibold">What this rule does</h3>
      <p>{text}</p>
      {problem && (
        <p role="alert" className="flex gap-2 text-blocked">
          <Icon name="problem" className="mt-0.75" />
          {problem}
        </p>
      )}
      {draft.when.times.length > 0 && <Week times={draft.when.times} />}
      {data && (
        <div role="status" className="flex flex-col gap-3 border-t border-line pt-4">
          {data.of === 0 ? (
            <p className="text-quiet">{draft.everyone ? "Nothing used the network" : "These programs did not use the network"} in the last {data.days} days, so there is nothing to compare with.</p>
          ) : (
            <>
              <div>
                <p className="text-quiet">In the last {data.days} days it covers</p>
                <p className="text-xl font-semibold">{short(data.matched)}</p>
                <p className="text-quiet">
                  of {count(data.of, "connection")}
                  {draft.everyone && data.matched > 0 && `, from ${count(data.programs, "program")}`}
                </p>
              </div>
              <span aria-hidden className="h-1.5 rounded-full bg-hover">
                {data.matched > 0 && <span className="block h-full min-w-1 rounded-full bg-accent" style={{ width: `${share}%` }} />}
              </span>
              {(draft.when.times.length > 0 || draft.when.limit) && <p className="text-sm text-quiet">At any time of day. The times and the data limit are not counted here.</p>}
            </>
          )}
          {data.addresses.length > 0 && (
            <ul className="flex flex-col gap-1">
              {data.addresses.map((a) => (
                <li key={a.remote} className="flex gap-3" title={a.remote}>
                  <span className="min-w-0 flex-1 truncate">{place(a.remote, a.host)}</span>
                  <span className="numbers text-quiet">{short(a.allowed + a.blocked)}</span>
                </li>
              ))}
            </ul>
          )}
          {data.used !== null && draft.when.limit && (
            <p className="text-quiet">
              Used {draft.when.limit.per === "day" ? "today" : `this ${draft.when.limit.per}`}: {round(bytes(data.used))} of {round(bytes(draft.when.limit.bytes))}.
            </p>
          )}
          <p className="flex gap-2 text-quiet">
            <Icon name={data.active ? "done" : "hour"} className="mt-0.75" />
            {data.active ? "Works as soon as you save it." : "Does nothing at this moment, because of its times, its limit, its profile or the mode."}
          </p>
          {data.findings.map((f, i) => (
            <p key={i} className="flex gap-2">
              <Icon name="problem" className="mt-0.75" />
              {findingText(f, id)}
            </p>
          ))}
        </div>
      )}
    </div>
  );
}
