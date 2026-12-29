import { useEffect, useMemo, useState } from "react";
import { change, run } from "../lib/actions";
import type { Command } from "../lib/commands";
import { useFilter } from "../lib/prefs";
import { useData, useWorld } from "../lib/service";
import { useShell } from "../lib/shell";
import { ACTION, count, directionIcon, fileName, full, lifetime, MODES, moment } from "../lib/words";
import type { Finding } from "../types/Finding";
import type { Mode } from "../types/Mode";
import type { Profile } from "../types/Profile";
import type { Rule } from "../types/Rule";
import { Button, Checkbox, Empty, Field, Select, TabBar, Tabs, TextInput } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import type { Column } from "../ui/List";
import { List } from "../ui/List";
import type { IconName } from "../ui/icons";
import { Icon, Labelled } from "../ui/icons";
import { ProgramName } from "../ui/ProgramIcon";
import { ACTION_ICON, ruleScope } from "./ProgramDetails";

type View = "rules" | "profiles" | "blocklists" | "snapshots";

export function Rules() {
  const [view, setView] = useFilter<View>("rules-view", "rules");
  const tabs = (
    <Tabs<View>
      value={view}
      onChange={setView}
      choices={[
        { id: "rules", name: "Rules", icon: "rules" },
        { id: "profiles", name: "Profiles", icon: "profile" },
        { id: "blocklists", name: "Blocklists", icon: "blocklist" },
        { id: "snapshots", name: "Snapshots", icon: "snapshot" },
      ]}
    />
  );
  switch (view) {
    case "profiles":
      return <Profiles tabs={tabs} />;
    case "blocklists":
      return <Blocklists tabs={tabs} />;
    case "snapshots":
      return <Snapshots tabs={tabs} />;
    default:
      return <RuleList tabs={tabs} />;
  }
}

const programOf = (r: Rule) => (r.program ? fileName(r.program) : "Every program");

function problemText(f: Finding, rules: Rule[]): string {
  const name = (id: number) => {
    const r = rules.find((x) => x.id === id);
    return r ? `${ACTION[r.action].toLowerCase()} ${programOf(r)} (${ruleScope(r).toLowerCase()})` : `rule ${id}`;
  };
  switch (f.kind) {
    case "missing":
      return "The file of this program is missing.";
    case "duplicate":
      return `Does the same as rule ${f.of}: ${name(f.of)}.`;
    case "conflict":
      return `Has no effect, because rule ${f.wins} decides: ${name(f.wins)}.`;
  }
}

function RuleList({ tabs }: { tabs: React.ReactNode }) {
  const shell = useShell();
  const { status } = useWorld();
  const mayEdit = status?.may_edit ?? false;
  const { data } = useData("rules", { cmd: "rules", args: {} }, ["rules"]);
  const { data: findings } = useData("findings", { cmd: "check_rules", args: {} }, ["rules"]);
  const { data: profiles } = useData("profiles", { cmd: "profiles", args: {} }, ["rules"]);
  const [show, setShow] = useFilter<"all" | "problems">("rules-show", "all");
  const [selected, setSelected] = useState<Set<number | string>>(new Set());
  const problems = useMemo(() => new Map((findings ?? []).map((f) => [f.rule, f])), [findings]);
  const profileName = (id: number | null) => profiles?.find((p) => p.id === id)?.name ?? "";
  const onlyProblems = show === "problems" && problems.size > 0;
  const rows = useMemo(() => {
    const words = shell.search.toLowerCase().split(/\s+/).filter(Boolean);
    return (data ?? []).filter((r) => {
      const text = `${r.name ?? ""} ${r.program ?? "every program"} ${ACTION[r.action]} ${ruleScope(r)}`.toLowerCase();
      return (!onlyProblems || problems.has(r.id)) && words.every((w) => text.includes(w));
    });
  }, [data, shell.search, onlyProblems, problems]);

  const commandsFor = (rules: Rule[]): Command[] => {
    const one = rules.length === 1 ? rules[0] : undefined;
    if (!mayEdit || rules.length === 0) return [];
    const commands: Command[] = [];
    if (one) {
      commands.push({ id: "edit-rule", icon: "edit", title: "Edit rule", keys: "F2", run: () => { shell.open({ kind: "rule", rule: one }); } });
      commands.push({ id: "copy-rule", icon: "copy", title: "Make a similar rule", run: () => { shell.open({ kind: "rule", rule: { ...one, id: 0 } }); } });
      commands.push({
        id: "switch-rule",
        icon: "switch",
        title: one.enabled ? "Switch rule off" : "Switch rule on",
        run: () => void change({ cmd: "save_rule", args: { rule: { ...one, enabled: !one.enabled } } }, one.enabled ? "The rule is switched off." : "The rule is switched on."),
      });
    }
    commands.push({
      id: "delete-rules",
      icon: "delete",
      title: one ? "Delete rule" : `Delete ${rules.length} rules`,
      keys: "Delete",
      run: () => void change({ cmd: "delete_rules", args: { ids: rules.map((r) => r.id) } }),
    });
    return commands;
  };
  const chosen = (data ?? []).filter((r) => selected.has(r.id));
  const { setPageCommands } = shell;
  useEffect(() => {
    setPageCommands(commandsFor(chosen));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the commands depend on exactly these
  }, [setPageCommands, data, selected, mayEdit]);

  const columns: Column<Rule>[] = [
    { id: "action", title: "Action", width: "6rem", value: (r) => r.action, cell: (r) => <Labelled icon={ACTION_ICON[r.action]} className={r.action === "allow" ? "" : "text-blocked"}>{ACTION[r.action]}</Labelled> },
    { id: "program", title: "Program", width: "minmax(8rem, 1fr)", value: programOf, cell: (r) => <ProgramName path={r.program ?? ""} name={r.name ? `${r.name} (${programOf(r)})` : programOf(r)} title={r.program ?? undefined} /> },
    {
      id: "scope",
      title: "Covers",
      width: "minmax(10rem, 1.6fr)",
      value: ruleScope,
      cell: (r) => {
        const problem = problems.get(r.id);
        if (!problem) return <Labelled icon={directionIcon(r.direction)}>{ruleScope(r)}</Labelled>;
        const text = problemText(problem, data ?? []);
        return (
          <span title={text}>
            <Labelled icon="problem">{text}</Labelled>
          </span>
        );
      },
    },
    { id: "lasts", title: "Lasts", width: "9rem", from: 48, value: (r) => (r.enabled ? r.lifetime.kind : "off"), cell: (r) => (r.enabled ? lifetime(r.lifetime) : "Switched off") },
    ...(profiles?.length ? [{ id: "profile", title: "Profile", width: "6rem", from: 56, value: (r: Rule) => profileName(r.profile), cell: (r: Rule) => profileName(r.profile) }] : []),
    { id: "id", title: "Rule", width: "3.5rem", right: true, from: 40, value: (r) => r.id, cell: (r) => r.id },
  ];
  return (
    <>
      <TabBar tabs={tabs}>
        {problems.size > 0 && (
          <Button
            icon="problem"
            aria-pressed={onlyProblems}
            onClick={() => {
              setShow(onlyProblems ? "all" : "problems");
            }}
          >
            {onlyProblems ? "Show all rules" : `Show ${count(problems.size, "rule")} with problems`}
          </Button>
        )}
        <Button
          icon="test"
          onClick={() => {
            shell.open({ kind: "simulate" });
          }}
        >
          Try out a connection
        </Button>
        {mayEdit && (
          <Button
            icon="add"
            primary
            onClick={() => {
              shell.open({ kind: "rule", rule: {} });
            }}
          >
            Add rule
          </Button>
        )}
      </TabBar>
      <List
        id="rules"
        label="Rules"
        rows={rows}
        columns={columns}
        rowKey={(r) => r.id}
        sort={{ by: "program", down: false }}
        view={`${show}|${shell.search}`}
        selected={selected}
        onSelect={setSelected}
        onOpen={(r) => {
          if (mayEdit) shell.open({ kind: "rule", rule: r });
        }}
        onMenu={(r, at) => {
          const commands = commandsFor(selected.has(r.id) ? chosen : [r]);
          if (commands.length) shell.menu("Rule", at, commands);
        }}
        emptyIcon={shell.search ? "search" : "rules"}
        empty={data === null ? "Loading the rules." : shell.search ? "No rule matches this search." : "Rules appear here when you allow or block a program."}
      />
    </>
  );
}

/** Rows of a short list that is not a table. */
function Rows({ children }: { children: React.ReactNode }) {
  return <ul className="min-h-0 flex-1 overflow-y-auto">{children}</ul>;
}

function Row({ icon, title, text, children }: { icon: IconName; title: React.ReactNode; text: React.ReactNode; children: React.ReactNode }) {
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-line/40 px-5 py-2.5">
      <Icon name={icon} size={16} className="text-quiet" />
      <div className="min-w-48 flex-1">
        <p>{title}</p>
        <p className="text-quiet">{text}</p>
      </div>
      <div className="flex gap-2">{children}</div>
    </li>
  );
}

function Profiles({ tabs }: { tabs: React.ReactNode }) {
  const { status } = useWorld();
  const mayEdit = status?.may_edit ?? false;
  const { data } = useData("profiles", { cmd: "profiles", args: {} }, ["rules", "status"]);
  const [editing, setEditing] = useState<Profile | null>(null);
  const [deleting, setDeleting] = useState<Profile | null>(null);
  const active = status?.profile ?? null;
  return (
    <>
      <TabBar tabs={tabs}>
        {mayEdit && (
          <Button
            icon="add"
            primary
            onClick={() => {
              setEditing({ id: 0, name: "", mode: null, networks: [] });
            }}
          >
            Add profile
          </Button>
        )}
      </TabBar>
      {data?.length === 0 && <Empty icon="profile">A profile, such as Home or Public, has its own rules and mode, and can switch on by itself on a network.</Empty>}
      <Rows>
        {data?.map((p) => (
          <Row
            key={p.id}
            icon="profile"
            title={
              <>
                <span className={p.id === active ? "font-semibold text-accent" : ""}>{p.name}</span>
                {p.id === active && " (active)"}
              </>
            }
            text={`${p.mode ? MODES.find((m) => m.id === p.mode)?.name : "Keeps the current mode"}. ${p.networks.length ? `Switches on at ${p.networks.join(", ")}` : "Switched by hand"}.`}
          >
            {mayEdit && (
              <>
                <Button icon="switch" onClick={() => void change({ cmd: "switch_profile", args: { id: p.id === active ? null : p.id } })}>{p.id === active ? "Switch off" : "Switch on"}</Button>
                <Button
                  icon="edit"
                  onClick={() => {
                    setEditing(p);
                  }}
                >
                  Edit
                </Button>
                <Button
                  icon="delete"
                  onClick={() => {
                    setDeleting(p);
                  }}
                >
                  Delete
                </Button>
              </>
            )}
          </Row>
        ))}
      </Rows>
      {editing && (
        <ProfileEditor
          profile={editing}
          networks={status?.networks ?? []}
          onClose={() => {
            setEditing(null);
          }}
        />
      )}
      {deleting && (
        <Dialog
          title={`Delete ${deleting.name}?`}
          submit="Delete profile"
          onClose={() => {
            setDeleting(null);
          }}
          onSubmit={() => {
            void change({ cmd: "delete_profile", args: { id: deleting.id } });
            setDeleting(null);
          }}
        >
          <p>Rules that only belong to this profile are deleted too. You can undo this.</p>
        </Dialog>
      )}
    </>
  );
}

function ProfileEditor({ profile, networks, onClose }: { profile: Profile; networks: string[]; onClose: () => void }) {
  const [name, setName] = useState(profile.name);
  const [mode, setMode] = useState<Mode | "">(profile.mode ?? "");
  const [chosen, setChosen] = useState(profile.networks);
  const all = [...new Set([...networks, ...profile.networks])];
  const submit = async () => {
    const saved = await change({ cmd: "save_profile", args: { profile: { id: profile.id, name, mode: mode || null, networks: chosen } } });
    if (saved) onClose();
  };
  return (
    <Dialog title={profile.id ? "Edit profile" : "Add profile"} submit="Save profile" onClose={onClose} onSubmit={() => void submit()}>
      <Field label="Name">
        {(id) => (
          <TextInput
            id={id}
            autoFocus
            required
            maxLength={60}
            value={name}
            onChange={(e) => {
              setName(e.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Mode">
        {(id) => (
          <Select
            id={id}
            value={mode}
            onChange={(e) => {
              setMode(e.target.value as Mode | "");
            }}
          >
            <option value="">Keep the current mode</option>
            {MODES.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <fieldset className="flex flex-col gap-2">
        <legend className="pb-1 text-quiet">Switch on by itself at these networks</legend>
        {all.length === 0 && <p>This PC is not connected to a network now. Edit the profile again when it is.</p>}
        {all.map((n) => (
          <Checkbox
            key={n}
            label={n}
            checked={chosen.includes(n)}
            onChange={(on) => {
              setChosen(on ? [...chosen, n] : chosen.filter((x) => x !== n));
            }}
          />
        ))}
      </fieldset>
    </Dialog>
  );
}

interface TextFile {
  path: string;
  name: string;
  text: string;
}

function Blocklists({ tabs }: { tabs: React.ReactNode }) {
  const { status } = useWorld();
  const mayEdit = status?.may_edit ?? false;
  const { data } = useData("blocklists", { cmd: "blocklists", args: {} }, ["rules"]);
  const [deleting, setDeleting] = useState<{ id: number; name: string } | null>(null);
  const add = async () => {
    const file = await run<TextFile>("open_text", { kind: "Lists of addresses", extensions: ["txt", "list", "netset", "ipset", "csv"] });
    if (file) await change({ cmd: "import_blocklist", args: { name: file.name, text: file.text } });
  };
  return (
    <>
      <TabBar tabs={tabs}>
        {mayEdit && <Button icon="import" primary onClick={() => void add()}>Import file</Button>}
      </TabBar>
      {data?.length === 0 && <Empty icon="blocklist">A blocklist is a text file with one address, network or range per line. No program can connect to them, except by a rule for that program and address.</Empty>}
      <Rows>
        {data?.map((b) => (
          <Row key={b.id} icon="blocklist" title={b.name} text={`${count(b.entries, "entry", "entries")}, imported ${full(b.added)}${b.enabled ? "" : ". Not in use"}`}>
            {mayEdit && (
              <>
                <Button icon="switch" onClick={() => void change({ cmd: "enable_blocklist", args: { id: b.id, enabled: !b.enabled } })}>{b.enabled ? "Stop using" : "Use"}</Button>
                <Button
                  icon="delete"
                  onClick={() => {
                    setDeleting(b);
                  }}
                >
                  Delete
                </Button>
              </>
            )}
          </Row>
        ))}
      </Rows>
      {deleting && (
        <Dialog
          title={`Delete ${deleting.name}?`}
          submit="Delete blocklist"
          onClose={() => {
            setDeleting(null);
          }}
          onSubmit={() => {
            void change({ cmd: "delete_blocklist", args: { id: deleting.id } });
            setDeleting(null);
          }}
        >
          <p>This cannot be undone. To use the list again, import its file again.</p>
        </Dialog>
      )}
    </>
  );
}

function Snapshots({ tabs }: { tabs: React.ReactNode }) {
  const { status } = useWorld();
  const mayEdit = status?.may_edit ?? false;
  const { data } = useData("snapshots", { cmd: "snapshots", args: {} }, ["rules"]);
  const [name, setName] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<{ id: number; name: string } | null>(null);
  return (
    <>
      <TabBar tabs={tabs}>
        {mayEdit && (
          <Button
            icon="snapshot"
            primary
            onClick={() => {
              setName(`Rules on ${moment(Date.now())}`);
            }}
          >
            Save snapshot
          </Button>
        )}
      </TabBar>
      {data?.length === 0 && <Empty icon="snapshot">A snapshot keeps all rules and profiles as they are now, so you can go back to them later.</Empty>}
      <Rows>
        {data?.map((s) => (
          <Row key={s.id} icon="snapshot" title={s.name} text={full(s.at)}>
            {mayEdit && (
              <>
                <Button icon="restore" onClick={() => void change({ cmd: "restore_snapshot", args: { id: s.id } }, `Restored ${s.name}.`)}>Restore</Button>
                <Button
                  icon="delete"
                  onClick={() => {
                    setDeleting(s);
                  }}
                >
                  Delete
                </Button>
              </>
            )}
          </Row>
        ))}
      </Rows>
      {name !== null && (
        <Dialog
          title="Save snapshot"
          submit="Save snapshot"
          onClose={() => {
            setName(null);
          }}
          onSubmit={() => {
            void change({ cmd: "save_snapshot", args: { name } });
            setName(null);
          }}
        >
          <Field label="Name">
            {(id) => (
              <TextInput
                id={id}
                autoFocus
                required
                maxLength={100}
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                }}
              />
            )}
          </Field>
        </Dialog>
      )}
      {deleting && (
        <Dialog
          title={`Delete ${deleting.name}?`}
          submit="Delete snapshot"
          onClose={() => {
            setDeleting(null);
          }}
          onSubmit={() => {
            void change({ cmd: "delete_snapshot", args: { id: deleting.id } });
            setDeleting(null);
          }}
        >
          <p>This cannot be undone. The rules in use now stay as they are.</p>
        </Dialog>
      )}
    </>
  );
}
