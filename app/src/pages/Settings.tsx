import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { change, fail, run } from "../lib/actions";
import { say } from "../lib/messages";
import { setPrefs, usePrefs } from "../lib/prefs";
import { asFailure, call, useData, useWorld } from "../lib/service";
import { useShell } from "../lib/shell";
import { count, duration, full } from "../lib/words";
import type { Config } from "../types/Config";
import { Button, Checkbox, Choices, Field, TextInput } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { Labelled } from "../ui/icons";
import { Themes } from "../ui/Themes";

function Part({ title, text, children }: { title: string; text?: string; children: ReactNode }) {
  return (
    <section className="grid grid-cols-[13rem_minmax(0,1fr)] gap-x-8 gap-y-3 rounded-lg border border-line bg-panel p-5 max-[64rem]:grid-cols-1">
      <div className="flex flex-col gap-1">
        <h2 className="font-semibold">{title}</h2>
        {text && <p className="text-quiet">{text}</p>}
      </div>
      <div className="flex min-w-0 flex-col items-start gap-4">{children}</div>
    </section>
  );
}

export function Settings() {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="flex max-w-240 flex-col gap-4 px-5 pt-1 pb-6 max-[34rem]:px-3">
        <Look />
        <Protection />
        <Service />
        <Transfer />
        <About />
      </div>
    </div>
  );
}

function Look() {
  const prefs = usePrefs();
  return (
    <Part title="Appearance">
      <Themes
        value={prefs.theme}
        onChange={(theme) => {
          setPrefs({ theme });
        }}
      />
      <Choices
        label="Row height"
        value={prefs.density}
        onChange={(density) => {
          setPrefs({ density });
        }}
        choices={[
          { id: "normal", name: "Normal rows" },
          { id: "compact", name: "Compact rows" },
        ]}
      />
    </Part>
  );
}

function Protection() {
  const { data } = useData("settings", { cmd: "settings", args: {} }, ["status"]);
  const [days, setDays] = useState("");
  useEffect(() => {
    if (data) setDays(String(data.history_days));
  }, [data]);
  if (!data) return null;
  const saveDays = () => {
    const n = Number(days);
    if (n === data.history_days) return;
    if (Number.isInteger(n) && n >= 1 && n <= 3650) void change({ cmd: "set_settings", args: { settings: { ...data, history_days: n } } });
    else {
      setDays(String(data.history_days));
      say({ text: "History can be kept from 1 to 3650 days.", failed: true });
    }
  };
  return (
    <Part title="Protection">
      <Checkbox
        label="Other programs need administrator approval to weaken protection"
        hint="Such as scripts that use the command line. Covers the mode, pauses, profiles, imports and these settings."
        checked={data.admin_approval}
        onChange={(admin_approval) => void change({ cmd: "set_settings", args: { settings: { ...data, admin_approval } } })}
      />
      {data.admin_approval && (
        <Checkbox
          label="Ask me each time in this app too"
          hint="Off: installing Sluice was the approval, so this app does not show the Windows prompt again."
          checked={!data.trust_app}
          onChange={(ask) => void change({ cmd: "set_settings", args: { settings: { ...data, trust_app: !ask } } })}
        />
      )}
      <Checkbox
        label="Remember the names of addresses"
        hint="Shows www.example.com instead of only a number. Everyone who uses this PC can then see which sites were visited. Switching it off deletes the names."
        checked={data.names}
        onChange={(names) => void change({ cmd: "set_settings", args: { settings: { ...data, names } } })}
      />
      <Field label="Days of history to keep">
        {(id) => (
          <TextInput
            id={id}
            type="number"
            min={1}
            max={3650}
            className="numbers w-28"
            value={days}
            onChange={(e) => {
              setDays(e.target.value);
            }}
            onBlur={saveDays}
            onKeyDown={(e) => {
              if (e.key === "Enter") saveDays();
            }}
          />
        )}
      </Field>
    </Part>
  );
}

function Service() {
  const { status, link } = useWorld();
  const [log, setLog] = useState<string[] | null>(null);
  const [state, setState] = useState<{ last_error: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void run<{ last_error: string | null }>("service_state").then(setState);
  }, [link.state]);
  const showLog = async () => {
    try {
      setLog(await call("log", { cmd: "log", args: { lines: 500 } }));
    } catch (e) {
      fail(asFailure(e));
    }
  };
  const restart = async () => {
    setBusy(true);
    await run("restart_service");
    setBusy(false);
  };
  return (
    <Part title="Service" text="It does the blocking, also while this window is closed and before anyone signs in.">
      <dl className="grid grid-cols-[8rem_minmax(0,1fr)] gap-y-1">
        <dt className="text-quiet">State</dt>
        <dd>
          {status ? (
            <Labelled icon="done">Running</Labelled>
          ) : link.state === "connecting" ? (
            "Connecting"
          ) : (
            <Labelled icon="problem" className="text-blocked">
              Not running
            </Labelled>
          )}
        </dd>
        {status && (
          <>
            <dt className="text-quiet">Running for</dt>
            <dd title={full(status.started)}>{duration(Date.now() - status.started)}</dd>
            <dt className="text-quiet">Version</dt>
            <dd>{status.version}</dd>
            <dt className="text-quiet">Filters in Windows</dt>
            <dd className="numbers">{status.filters}</dd>
          </>
        )}
        <dt className="text-quiet">Last error</dt>
        <dd className="selectable">{state?.last_error ?? "None"}</dd>
      </dl>
      <div className="flex gap-2">
        <Button icon={status ? "restart" : "resume"} disabled={busy} onClick={() => void restart()}>
          {status ? "Restart service" : "Start service"}
        </Button>
        {status && <Button icon="log" onClick={() => void showLog()}>Show log</Button>}
      </div>
      {log && (
        <Dialog
          title="Log since the service started"
          wide
          onClose={() => {
            setLog(null);
          }}
        >
          <pre tabIndex={0} className="selectable max-h-96 overflow-auto font-mono text-sm whitespace-pre-wrap">
            {log.join("\n")}
          </pre>
        </Dialog>
      )}
    </Part>
  );
}

interface TextFile {
  path: string;
  name: string;
  text: string;
}

function Transfer() {
  const [file, setFile] = useState<{ path: string; config: Config } | null>(null);
  const exportAll = async () => {
    try {
      const config = await call("config", { cmd: "export", args: {} });
      const path = await run<string>("save_text", { name: "sluice-rules.json", text: JSON.stringify(config, null, 2) });
      if (path) say({ text: `Exported ${count(config.rules.length, "rule")} to ${path}.` });
    } catch (e) {
      fail(asFailure(e));
    }
  };
  const choose = async () => {
    const picked = await run<TextFile>("open_text", { kind: "Sluice rules", extensions: ["json"] });
    if (!picked) return;
    try {
      const config = JSON.parse(picked.text) as Config;
      if (typeof config.sluice !== "number" || !Array.isArray(config.rules)) throw new Error();
      setFile({ path: picked.path, config });
    } catch {
      say({ text: `${picked.name} is not an export of Sluice.`, failed: true });
    }
  };
  const importAll = async (path: string, config: Config) => {
    setFile(null);
    try {
      say({ text: await call("done", { cmd: "import", args: { config } }), undo: true });
      return;
    } catch (e) {
      const failure = asFailure(e);
      if (failure.kind !== "needs_admin") {
        fail(failure);
        return;
      }
    }
    if ((await run("approve_import", { path })) !== null) say({ text: "The import was approved and made.", undo: true });
  };
  return (
    <Part title="Rules as a file" text="Holds all lasting rules, the profiles and the mode. It can be read on another PC with Sluice.">
      <div className="flex gap-2">
        <Button icon="export" onClick={() => void exportAll()}>Export rules</Button>
        <Button icon="import" onClick={() => void choose()}>Import rules</Button>
      </div>
      {file && (
        <Dialog
          title="Replace all rules?"
          submit="Replace rules"
          onClose={() => {
            setFile(null);
          }}
          onSubmit={() => void importAll(file.path, file.config)}
        >
          <p>
            The file holds {count(file.config.rules.length, "rule")} and {count(file.config.profiles.length, "profile")}. They replace the ones you have, and the mode changes too. You can undo the change of the rules.
          </p>
        </Dialog>
      )}
    </Part>
  );
}

function About() {
  const { open } = useShell();
  const { status } = useWorld();
  return (
    <Part title="Help">
      <p>Sluice works without a kernel driver. It cannot stop programs that run as administrator and change Windows itself, and it does not look inside connections.</p>
      <div className="flex flex-wrap gap-2">
        <Button
          icon="keyboard"
          onClick={() => {
            open({ kind: "shortcuts" });
          }}
        >
          Show keyboard shortcuts
        </Button>
        {status?.may_edit && (
          <Button
            icon="settings"
            onClick={() => {
              open({ kind: "setup" });
            }}
          >
            Run the setup again
          </Button>
        )}
      </div>
    </Part>
  );
}
