import { invoke } from "@tauri-apps/api/core";
import type { Failure } from "../types/Failure";
import type { Request } from "../types/Request";
import { asFailure, call } from "./service";
import { say } from "./messages";

/** Changes that can be taken back with "Undo". */
const UNDOABLE = new Set<Request["cmd"]>(["set_access", "save_rule", "save_rules", "finish_setup", "delete_rules", "answer", "restore_snapshot", "import", "save_profile", "delete_profile"]);

/**
 * Sends a change, asks for administrator approval if the service wants it, and
 * tells the user what happened. Returns true if it worked.
 */
export async function change(request: Request, done?: string): Promise<boolean> {
  try {
    const text = await call("done", request);
    say({ text: done ?? text, undo: UNDOABLE.has(request.cmd) });
    return true;
  } catch (error) {
    const failure = asFailure(error);
    if (failure.kind !== "needs_admin") return fail(failure);
  }
  try {
    await invoke("approve", { request });
    say({ text: done ?? "The change was approved and made.", undo: UNDOABLE.has(request.cmd) });
    return true;
  } catch (error) {
    return fail(asFailure(error));
  }
}

export function fail(failure: Failure): false {
  say({ text: failure.message, failed: true });
  return false;
}

/** Runs one of the app's own commands and reports an error. */
export async function run<T>(command: string, args?: Record<string, unknown>): Promise<T | null> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    fail(asFailure(error));
    return null;
  }
}

export const undo = () => change({ cmd: "undo", args: {} });
