import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import { change } from "../lib/actions";
import { setPrefs, usePrefs } from "../lib/prefs";
import { usePrograms } from "../lib/programs";
import type { TimesId, When } from "../lib/rules";
import { ALWAYS, check, NEW_RULE, TIMES, timesId, whenOf, whenText } from "../lib/rules";
import { useData, useWorld } from "../lib/service";
import { useShell } from "../lib/shell";
import { count, MODES } from "../lib/words";
import type { Mode } from "../types/Mode";
import type { Rule } from "../types/Rule";
import { Button, Checkbox, Field, Select, TextInput } from "../ui/controls";
import type { IconName } from "../ui/icons";
import { Icon, Mark } from "../ui/icons";
import { ProgramIcon } from "../ui/ProgramIcon";
import { ProgramPicker } from "../ui/ProgramPicker";
import { Themes } from "../ui/Themes";
import { WhenEditor } from "../ui/When";

type StepId = "welcome" | "mode" | "programs" | "when" | "options" | "finish";
const NAMES: Record<StepId, string> = { welcome: "Welcome", mode: "Protection", programs: "Programs", when: "Times", options: "Options", finish: "Finish" };

const FACTS: { icon: IconName; text: string }[] = [
  { icon: "programs", text: "See which programs use your network, and how much." },
  { icon: "block", text: "Block the ones you choose, always or only at certain times." },
  { icon: "done", text: "It works in the background, also while this window is closed." },
];

/** The first steps with Sluice. Nothing changes before the last one. */
export function Setup({ onClose }: { onClose: () => void }) {
  const shell = useShell();
  const prefs = usePrefs();
  const { status } = useWorld();
  const { data: settings } = useData("settings", { cmd: "settings", args: {} }, ["status"]);
  const { nameOf } = usePrograms();
  const [step, setStep] = useState<StepId>("welcome");
  const [mode, setMode] = useState<Mode>(status && status.mode !== "off" ? status.mode : "block_chosen");
  const [programs, setPrograms] = useState<string[]>([]);
  const [when, setWhen] = useState<When>(ALWAYS);
  /** Programs that differ from `when`. */
  const [own, setOwn] = useState<Record<string, When>>({});
  const [names, setNames] = useState<boolean | null>(null);
  const [days, setDays] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);

  // Where only allowed programs connect, the list says who they are.
  const allows = mode === "block_all";
  const steps: StepId[] = ["welcome", "mode", "programs", ...(programs.length ? (["when"] as const) : []), "options", "finish"];
  const at = steps.indexOf(step);
  useEffect(() => {
    heading.current?.focus();
  }, [step]);

  const rules = programs.map((program): Rule => ({ ...NEW_RULE, ...whenOf(own[program] ?? when), action: allows ? "allow" : "block", program }));
  const wantsNames = names ?? settings?.names ?? false;
  const wantedDays = Number(days ?? settings?.history_days ?? 30);
  const problem = (): string | null => {
    if (step === "when") return rules.map(check).find(Boolean) ?? null;
    if (step === "options" && !(Number.isInteger(wantedDays) && wantedDays >= 1 && wantedDays <= 3650)) return "History can be kept from 1 to 3650 days.";
    return null;
  };
  const go = (by: number) => {
    const bad = by > 0 ? problem() : null;
    setError(bad);
    if (!bad) setStep(steps[at + by] ?? step);
  };
  const end = async (setup: boolean) => {
    if (!settings || busy) return;
    setBusy(true);
    const ok = await change({ cmd: "finish_setup", args: { setup: setup ? { mode, rules, settings: { ...settings, names: wantsNames, history_days: wantedDays } } : null } });
    setBusy(false);
    if (!ok) return;
    if (setup) shell.go("overview");
    onClose();
  };

  const title: Record<StepId, string> = {
    welcome: "Welcome to Sluice",
    mode: "How should Sluice protect this PC?",
    programs: allows ? "Which programs may use the network?" : "Which programs do you want to block?",
    when: allows ? "When may they connect?" : "When should they be blocked?",
    options: "A few last choices",
    finish: "Ready",
  };
  const body: Record<StepId, () => ReactNode> = {
    welcome: () => (
      <>
        <p>Set it up in a minute. You can change everything later, and nothing is blocked before you finish.</p>
        <ul className="flex flex-col gap-3">
          {FACTS.map((f) => (
            <li key={f.text} className="flex gap-3">
              <Icon name={f.icon} size={18} className="mt-0.25 text-accent" />
              {f.text}
            </li>
          ))}
        </ul>
      </>
    ),
    mode: () => (
      <div role="radiogroup" aria-label="Protection" className="flex flex-col gap-2">
        {MODES.filter((m) => m.id !== "off").map((m) => (
          <label key={m.id} className="relative flex items-start gap-3 rounded-lg border border-line bg-panel p-4 hover:bg-hover has-checked:border-accent has-checked:bg-selected has-focus-visible:outline-2 has-focus-visible:outline-accent">
            <input
              type="radio"
              name="mode"
              className="absolute inset-0 opacity-0"
              checked={mode === m.id}
              onChange={() => {
                // The list means something else now.
                if ((m.id === "block_all") !== allows) {
                  setPrograms([]);
                  setOwn({});
                  setWhen(ALWAYS);
                }
                setMode(m.id);
              }}
            />
            <Icon name={m.icon} size={18} className={`mt-0.25 ${mode === m.id ? "text-accent" : "text-quiet"}`} />
            <span className="flex-1">
              <span className="font-semibold">{m.name}</span>
              {m.id === "block_chosen" && <span className="text-quiet"> (recommended)</span>}
              <span className="block text-quiet">{m.text}</span>
            </span>
            {mode === m.id && <Icon name="done" size={16} className="mt-0.5 text-accent" />}
          </label>
        ))}
      </div>
    ),
    programs: () => (
      <>
        <p className="text-quiet">
          {allows ? "Everything else is blocked. Parts of Windows that the network needs always work." : "Choose as many as you like, or none. You can block a program at any time from the list of programs."}
        </p>
        <ProgramPicker chosen={programs} onChange={setPrograms} className="h-80 max-h-[45vh]" />
        <p role="status" className="text-quiet">
          {programs.length ? `${count(programs.length, "program")} chosen` : "No program chosen"}
        </p>
      </>
    ),
    when: () => (
      <>
        <WhenEditor value={when} onChange={setWhen} limits={!allows} />
        <h3 className="border-t border-line pt-4 font-semibold">Different for single programs</h3>
        <ul className="flex flex-col">
          {programs.map((p) => (
            <OwnTimes
              key={p}
              path={p}
              name={nameOf(p)}
              value={own[p] ?? null}
              limits={!allows}
              onChange={(w) => {
                const rest = Object.fromEntries(Object.entries(own).filter(([k]) => k !== p));
                setOwn(w ? { ...rest, [p]: w } : rest);
              }}
            />
          ))}
        </ul>
      </>
    ),
    options: () => (
      <>
        <Themes
          value={prefs.theme}
          onChange={(theme) => {
            setPrefs({ theme });
          }}
        />
        <Checkbox label="Remember the names of addresses" hint="Shows www.example.com instead of only a number. Everyone who uses this PC can then see which sites were visited." checked={wantsNames} onChange={setNames} />
        <Field label="Days of history to keep">
          {(id) => (
            <TextInput
              id={id}
              type="number"
              min={1}
              max={3650}
              className="numbers w-28"
              value={days ?? String(settings?.history_days ?? 30)}
              onChange={(e) => {
                setDays(e.target.value);
              }}
            />
          )}
        </Field>
      </>
    ),
    finish: () => (
      <>
        <dl className="grid grid-cols-[9rem_minmax(0,1fr)] gap-x-4 gap-y-3 max-[34rem]:grid-cols-1">
          <dt className="text-quiet">Protection</dt>
          <dd>{MODES.find((m) => m.id === mode)?.name}</dd>
          <dt className="text-quiet">{allows ? "Allowed" : "Blocked"}</dt>
          <dd>
            {programs.length === 0 && "No program yet"}
            <ul className="flex max-h-52 flex-col gap-2 overflow-y-auto">
              {programs.map((p) => (
                <li key={p} className="flex items-start gap-2.5">
                  <span className="mt-0.5">
                    <ProgramIcon path={p} />
                  </span>
                  <span className="min-w-0">
                    {nameOf(p)}
                    <span className="block text-quiet">{whenText(own[p] ?? when)}</span>
                  </span>
                </li>
              ))}
            </ul>
          </dd>
          <dt className="text-quiet">Names of addresses</dt>
          <dd>{wantsNames ? "Remembered" : "Not remembered"}</dd>
          <dt className="text-quiet">History</dt>
          <dd>{count(wantedDays, "day")}</dd>
        </dl>
        <p className="text-quiet">Your existing rules stay. Undo takes the new ones back.</p>
      </>
    ),
  };

  return (
    <section aria-label="Setup" className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-5 pb-5">
      <div className="flex w-full max-w-170 flex-1 flex-col gap-5">
        <ol className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm max-[34rem]:hidden" aria-label="Steps">
          {steps.map((s, i) => (
            <li key={s} aria-current={s === step ? "step" : undefined} className={`flex items-center gap-1.5 ${s === step ? "font-semibold" : "text-quiet"}`}>
              <span aria-hidden className={`h-1 w-6 rounded-full ${i <= at ? "bg-accent" : "bg-selected"}`} />
              {NAMES[s]}
            </li>
          ))}
        </ol>
        {step === "welcome" && <Mark className="mt-6 h-12 self-start max-[34rem]:hidden" />}
        <h2 ref={heading} tabIndex={-1} className="text-xl font-semibold outline-none">
          {title[step]}
        </h2>
        <div className="flex flex-col gap-4">{body[step]()}</div>
        {error && (
          <p role="alert" className="text-blocked">
            {error}
          </p>
        )}
      </div>
      <footer className="sticky -bottom-5 mt-5 flex w-full max-w-170 items-center gap-2 border-t border-line bg-bg py-3">
        <Button disabled={busy} onClick={() => void end(false)}>
          {status?.setup_done ? "Cancel" : "Skip the setup"}
        </Button>
        <span className="flex-1" />
        {at > 0 && (
          <Button
            disabled={busy}
            onClick={() => {
              go(-1);
            }}
          >
            Back
          </Button>
        )}
        {step === "finish" ? (
          <Button primary disabled={busy || !settings} onClick={() => void end(true)}>
            Finish the setup
          </Button>
        ) : (
          <Button
            primary
            onClick={() => {
              go(1);
            }}
          >
            {step === "welcome" ? "Begin" : "Next"}
          </Button>
        )}
      </footer>
    </section>
  );
}

/** One program of the list, with the choice to treat it differently. */
function OwnTimes({ path, name, value, limits, onChange }: { path: string; name: string; value: When | null; limits: boolean; onChange: (w: When | null) => void }) {
  const [open, setOpen] = useState(false);
  const id: TimesId | "same" = value ? (value.limit || open ? "own" : timesId(value.times)) : "same";
  return (
    <li className="flex flex-col gap-3 border-b border-line/40 py-2 last:border-0">
      <div className="flex items-center gap-3">
        <ProgramIcon path={path} />
        <span className="min-w-0 flex-1 truncate" title={path}>
          {name}
        </span>
        <Select
          aria-label={`Times for ${name}`}
          value={id}
          onChange={(e) => {
            const wanted = e.target.value;
            const ready = TIMES.find((t) => t.id === wanted);
            setOpen(wanted === "own");
            onChange(wanted === "same" ? null : ready ? { times: [...ready.times], limit: null } : { times: [{ days: 127, from: 480, to: 1200 }], limit: null });
          }}
        >
          <option value="same">As above</option>
          {TIMES.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
          <option value="own">Own times</option>
        </Select>
      </div>
      {id === "own" && value && (
        <div className="pb-2 pl-7">
          <WhenEditor value={value} onChange={onChange} limits={limits} week={false} />
        </div>
      )}
    </li>
  );
}
