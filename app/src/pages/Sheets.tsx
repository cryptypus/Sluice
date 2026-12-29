import { useState } from "react";
import { change, fail, run } from "../lib/actions";
import type { Command } from "../lib/commands";
import { isAddress } from "../lib/rules";
import { asFailure, call, useData } from "../lib/service";
import type { Sheet } from "../lib/shell";
import { ACTION, count, why } from "../lib/words";
import type { Decision } from "../types/Decision";
import type { Direction } from "../types/Direction";
import type { ProgramRow } from "../types/ProgramRow";
import type { Protocol } from "../types/Protocol";
import { Button, Choices, Field, Keys, Select, TextInput } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { Icon } from "../ui/icons";
import { RuleBuilder } from "./RuleBuilder";
import { WaitingList } from "./Waiting";

export function Sheets({ sheet, onClose, commands }: { sheet: Sheet; onClose: () => void; commands: Command[] }) {
  switch (sheet.kind) {
    case "rule":
      return <RuleBuilder start={sheet.rule} onClose={onClose} />;
    case "setup":
      // Shown by the window itself, in place of the page.
      return null;
    case "simulate":
      return <Simulator program={sheet.program ?? ""} onClose={onClose} />;
    case "note":
      return <Note program={sheet.program} onClose={onClose} />;
    case "group":
      return <Group programs={sheet.programs} onClose={onClose} />;
    case "forget":
      return <Forget programs={sheet.programs} onClose={onClose} />;
    case "waiting":
      return (
        <Dialog title="Programs that wait for your answer" onClose={onClose} wide>
          <WaitingList />
        </Dialog>
      );
    case "shortcuts":
      return (
        <Dialog title="Keyboard shortcuts" onClose={onClose}>
          <dl className="grid grid-cols-[1fr_auto] items-center gap-y-2">
            {commands
              .filter((c) => c.keys)
              .map((c) => (
                <div key={c.id} className="contents">
                  <dt className="flex items-center gap-3">
                    <span className="flex w-3.5 text-quiet">{c.icon && <Icon name={c.icon} />}</span>
                    {c.title}
                  </dt>
                  <dd className="flex justify-end">
                    <Keys keys={c.keys ?? ""} />
                  </dd>
                </div>
              ))}
          </dl>
          <p className="text-quiet">In a list: arrow keys move, Shift selects a range, Space adds a row, Enter shows details, Shift+F10 opens the menu. More actions are listed once a program is selected.</p>
        </Dialog>
      );
  }
}

function ProgramField({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const pick = async () => {
    const path = await run<string>("pick_program");
    if (path) onChange(path);
  };
  return (
    <Field label="Program">
      {(id) => (
        <div className="flex gap-2">
          <TextInput
            id={id}
            className="flex-1 font-mono text-sm"
            value={value}
            required
            onChange={(e) => {
              onChange(e.target.value);
            }}
          />
          <Button icon="file" onClick={() => void pick()}>Choose file</Button>
        </div>
      )}
    </Field>
  );
}

function Simulator({ program: start, onClose }: { program: string; onClose: () => void }) {
  const [program, setProgram] = useState(start);
  const [direction, setDirection] = useState<Direction>("out");
  const [remote, setRemote] = useState("");
  const [port, setPort] = useState("443");
  const [protocol, setProtocol] = useState<Protocol>("tcp");
  const [decision, setDecision] = useState<Decision | null>(null);
  const { data: rules } = useData("rules", { cmd: "rules", args: {} }, ["rules"]);
  const { data: lists } = useData("blocklists", { cmd: "blocklists", args: {} }, ["rules"]);
  const [error, setError] = useState<string | null>(null);
  const ask = async () => {
    setDecision(null);
    setError(null);
    try {
      setDecision(await call("decision", { cmd: "simulate", args: { question: { program, direction, remote: remote.trim(), port: Number(port), protocol } } }));
    } catch (e) {
      const f = asFailure(e);
      setError(isAddress(remote) ? f.message : "Enter an IP address, such as 93.184.215.14.");
    }
  };
  const id = decision?.why && "id" in decision.why ? decision.why.id : null;
  const rule = decision?.why?.kind === "rule" ? rules?.find((r) => r.id === id) : undefined;
  const list = decision?.why?.kind === "blocklist" ? lists?.find((b) => b.id === id) : undefined;
  return (
    <Dialog title="Try out a connection" submit="Try out" onClose={onClose} onSubmit={() => void ask()} wide>
      <p className="text-quiet">Shows what the rules would do now. Nothing is sent.</p>
      <ProgramField value={program} onChange={setProgram} />
      <Choices<Direction>
        label="Direction"
        value={direction}
        onChange={setDirection}
        choices={[
          { id: "out", name: "Outgoing", icon: "out" },
          { id: "in", name: "Incoming", icon: "in" },
        ]}
      />
      <div className="grid grid-cols-[2fr_1fr_1fr] gap-3 max-[34rem]:grid-cols-1">
        <Field label="IP address">
          {(fid) => (
            <TextInput
              id={fid}
              className="font-mono text-sm"
              required
              value={remote}
              onChange={(e) => {
                setRemote(e.target.value);
              }}
            />
          )}
        </Field>
        <Field label={direction === "in" ? "Port on this PC" : "Port"}>
          {(fid) => (
            <TextInput
              id={fid}
              type="number"
              min={1}
              max={65535}
              required
              value={port}
              onChange={(e) => {
                setPort(e.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Protocol">
          {(fid) => (
            <Select
              id={fid}
              value={protocol}
              onChange={(e) => {
                setProtocol(e.target.value as Protocol);
              }}
            >
              <option value="tcp">TCP</option>
              <option value="udp">UDP</option>
            </Select>
          )}
        </Field>
      </div>
      <div role="status">
        {error && <p className="text-blocked">{error}</p>}
        {decision && (
          <div className="flex gap-2">
          <Icon name={decision.allowed ? "allow" : "block"} size={16} className={`mt-0.5 ${decision.allowed ? "" : "text-blocked"}`} />
          <p>
            <span className={`font-semibold ${decision.allowed ? "" : "text-blocked"}`}>{decision.allowed ? "It would connect" : "It would be blocked"}</span>
            {decision.ask && ", and Sluice would ask you"}. Decided by:{" "}
            {rule ? `rule ${rule.id}, ${ACTION[rule.action].toLowerCase()}` : list ? `the blocklist ${list.name}` : why(decision.why).toLowerCase()}. Windows Firewall has its own rules and can still block it.
          </p>
          </div>
        )}
      </div>
    </Dialog>
  );
}

function Note({ program, onClose }: { program: ProgramRow; onClose: () => void }) {
  const [note, setNote] = useState(program.note);
  return (
    <Dialog
      title={`Note for ${program.name}`}
      submit="Save note"
      onClose={onClose}
      onSubmit={() => {
        void change({ cmd: "set_note", args: { program: program.id, note } }).then((ok) => {
          if (ok) onClose();
        });
      }}
    >
      <Field label="Note">
        {(id) => (
          <textarea
            id={id}
            autoFocus
            maxLength={2000}
            rows={4}
            className="rounded border border-line bg-bg p-2"
            value={note}
            onChange={(e) => {
              setNote(e.target.value);
            }}
          />
        )}
      </Field>
    </Dialog>
  );
}

function Group({ programs, onClose }: { programs: ProgramRow[]; onClose: () => void }) {
  const [group, setGroup] = useState(programs[0]?.group ?? "");
  const { data } = useData("programs", { cmd: "programs", args: {} }, []);
  const groups = [...new Set((data ?? []).map((p) => p.group).filter(Boolean))];
  return (
    <Dialog
      title={programs.length === 1 ? `Group of ${programs[0]?.name}` : `Group of ${programs.length} programs`}
      submit="Save group"
      onClose={onClose}
      onSubmit={() => {
        void change({ cmd: "set_group", args: { programs: programs.map((p) => p.id), group } }).then((ok) => {
          if (ok) onClose();
        });
      }}
    >
      <Field label="Group" hint="Choose a group or type a new name. Leave it empty for no group.">
        {(id) => (
          <>
            <TextInput
              id={id}
              autoFocus
              list="groups"
              maxLength={60}
              value={group}
              onChange={(e) => {
                setGroup(e.target.value);
              }}
            />
            <datalist id="groups">
              {groups.map((g) => (
                <option key={g} value={g} />
              ))}
            </datalist>
          </>
        )}
      </Field>
    </Dialog>
  );
}

function Forget({ programs, onClose }: { programs: ProgramRow[]; onClose: () => void }) {
  const what = programs.length === 1 ? (programs[0]?.name ?? "") : count(programs.length, "program");
  const submit = async () => {
    try {
      await change({ cmd: "forget_programs", args: { programs: programs.map((p) => p.id) } });
    } catch (e) {
      fail(asFailure(e));
    }
    onClose();
  };
  return (
    <Dialog title={`Remove ${what} from the list?`} submit="Remove and delete history" onClose={onClose} onSubmit={() => void submit()}>
      <p>The history and data use of {programs.length === 1 ? "this program" : "these programs"} are deleted. This cannot be undone. A program appears again when it uses the network.</p>
    </Dialog>
  );
}
