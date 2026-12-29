import type { ProgramRow } from "./types/ProgramRow";
import type { Reply } from "./types/Reply";
import type { Request } from "./types/Request";
import type { Rule } from "./types/Rule";
import type { Speed } from "./types/Speed";
import type { Status } from "./types/Status";
import type { Summary } from "./types/Summary";

const NOTHING: Summary = { steps: [], programs: [], addresses: [], new_programs: [] };
const STILL: Speed = { step_ms: 2000, samples: Array.from({ length: 150 }, () => [0, 0]), programs: [] };

/** Stands in for the service in tests of the interface. */
export const service = {
  status: null as Status | null,
  programs: [] as ProgramRow[],
  rules: [] as Rule[],
  waiting: [] as Extract<Reply, { kind: "waiting" }>["data"],
  /** Every request that would change something. */
  changes: [] as Request[],
  commands: [] as { command: string; args: unknown }[],
  summary: NOTHING,
  speed: STILL,
  installed: [{ name: "Chat", path: "C:\\Chat\\chat.exe" }],
  needsAdmin: false,
  handlers: [] as ((e: { payload: unknown }) => void)[],
  revision: 1,
};

export function program(id: number, change: Partial<ProgramRow> = {}): ProgramRow {
  return {
    id,
    name: `Program ${id}`,
    path: `C:\\Apps\\p${id}.exe`,
    signature: { kind: "unsigned" },
    last_seen: 1_000_000 - id,
    outgoing: null,
    incoming: null,
    ends: null,
    more_rules: false,
    note: "",
    group: "",
    waiting: false,
    essential: false,
    strip: "",
    blocked: 0,
    ...change,
  };
}

export function reset() {
  service.status = {
    version: "1.0.0",
    mode: "block_chosen",
    protecting: true,
    paused_until: null,
    problems: [],
    blocked_programs: 0,
    waiting: 0,
    filters: 60,
    profile: null,
    networks: ["Home"],
    started: Date.now(),
    may_edit: true,
    undo: null,
    setup_done: true,
    limited_to: null,
  };
  service.programs = [];
  service.rules = [];
  service.waiting = [];
  service.changes = [];
  service.commands = [];
  service.needsAdmin = false;
  service.summary = NOTHING;
  service.speed = STILL;
}

function answer(request: Request): Reply {
  if (!service.status) throw { kind: "unreachable", message: "The Sluice service is not running." };
  switch (request.cmd) {
    case "status":
      return { kind: "status", data: service.status };
    case "programs":
      return { kind: "programs", data: service.programs };
    case "program": {
      const row = service.programs.find((p) => p.id === request.args.id);
      if (!row) throw { kind: "invalid", message: "This program is not in the list any more." };
      return { kind: "program", data: { row, sha256: "ab".repeat(32), size: 1000, modified: 1, first_seen: 1, missing: false, rules: service.rules } };
    }
    case "rules":
      return { kind: "rules", data: service.rules };
    case "waiting":
      return { kind: "waiting", data: service.waiting };
    case "check_rules":
      return { kind: "findings", data: [] };
    case "preview_rule":
      return { kind: "preview", data: { days: 7, matched: 40, of: 100, programs: 1, addresses: [], used: null, active: true, findings: [] } };
    case "simulate":
      return { kind: "decision", data: { allowed: false, ask: false, why: { kind: "mode" } } };
    case "settings":
      return { kind: "settings", data: { admin_approval: true, trust_app: true, history_days: 30, names: false } };
    case "summary":
      return { kind: "summary", data: service.summary };
    case "speed":
      return { kind: "speed", data: service.speed };
    case "connections":
    case "history":
    case "usage":
    case "alerts":
    case "profiles":
    case "snapshots":
    case "blocklists":
      return { kind: request.cmd, data: [] };
    default:
      if (service.needsAdmin) throw { kind: "needs_admin", message: "This change needs administrator approval." };
      service.changes.push(request);
      return { kind: "done", data: "It is done." };
  }
}

export async function invoke(command: string, args: { request?: Request } = {}): Promise<unknown> {
  await Promise.resolve();
  if (command === "request" && args.request) return structuredClone(answer(args.request));
  service.commands.push({ command, args });
  if (command === "installed_programs") return service.installed;
  if (command === "service_state") return { installed: true, running: false, last_error: null };
  return null;
}

export async function listen(_: string, handler: (e: { payload: unknown }) => void) {
  service.handlers.push(handler);
  return Promise.resolve(() => undefined);
}

/** Tells the app that something changed, or that the service is gone. */
export function tell() {
  const n = ++service.revision;
  const payload = service.status
    ? { state: "changed", revisions: { status: n, programs: n, rules: n, activity: n, waiting: n } }
    : { state: "lost", failure: { kind: "unreachable", message: "The Sluice service is not running." } };
  service.handlers.forEach((h) => {
    h({ payload });
  });
}
