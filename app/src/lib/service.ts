import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { Failure } from "../types/Failure";
import type { Reply } from "../types/Reply";
import type { Request } from "../types/Request";
import type { Revisions } from "../types/Revisions";
import type { Status } from "../types/Status";

export type Topic = keyof Revisions;
type Kind = Reply["kind"];
type DataOf = { [R in Reply as R["kind"]]: R["data"] };
type Data<K extends Kind> = DataOf[K];

export function asFailure(error: unknown): Failure {
  if (error && typeof error === "object" && "message" in error && "kind" in error) return error as Failure;
  return { kind: "internal", message: String(error instanceof Error ? error.message : error) };
}

/** Sends a request and checks that the answer is of the expected kind. */
export async function call<K extends Kind>(kind: K, request: Request): Promise<Data<K>> {
  const reply = await invoke<Reply>("request", { request });
  if (reply.kind !== kind) throw new Error("The service gave an unexpected answer.");
  return reply.data as Data<K>;
}

export type Link = { state: "connecting" } | { state: "connected" } | { state: "lost"; failure: Failure };

interface World {
  link: Link;
  revisions: Revisions;
  status: Status | null;
}

let world: World = {
  link: { state: "connecting" },
  revisions: { status: 0, programs: 0, rules: 0, activity: 0, waiting: 0 },
  status: null,
};
const listeners = new Set<() => void>();

function update(change: Partial<World>) {
  world = { ...world, ...change };
  listeners.forEach((l) => l());
}

async function refreshStatus() {
  try {
    const status = await call("status", { cmd: "status", args: {} });
    update({ status, link: { state: "connected" } });
  } catch (error) {
    update({ link: { state: "lost", failure: asFailure(error) }, status: null });
  }
}

type ServiceEvent = { state: "changed"; revisions: Revisions } | { state: "lost"; failure: Failure };

/** Starts to follow the service. Called once per window. */
export function followService() {
  void listen<ServiceEvent>("service", ({ payload }) => {
    if (payload.state === "lost") {
      update({ link: { state: "lost", failure: payload.failure }, status: null });
      return;
    }
    const { revisions } = payload;
    const stale = revisions.status !== world.revisions.status || world.link.state !== "connected";
    update({ revisions });
    if (stale) void refreshStatus();
  });
  void refreshStatus();
}

export function useWorld(): World {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => world,
  );
}

export interface Loaded<T> {
  data: T | null;
  failure: Failure | null;
  reload: () => void;
}

/**
 * Loads something and loads it again when one of the topics changes. Never
 * runs twice at the same time, and keeps the old data until new data is there.
 */
export function useData<K extends Kind>(kind: K, request: Request, topics: Topic[], paused = false): Loaded<Data<K>> {
  const { revisions, link } = useWorld();
  const [data, setData] = useState<Data<K> | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const key = JSON.stringify(request);
  const version = topics.map((t) => revisions[t]).join();
  const connected = link.state === "connected";
  const running = useRef(false);
  const again = useRef(false);
  const latest = useRef(key);
  latest.current = key;

  const load = useCallback(async () => {
    if (running.current) {
      again.current = true;
      return;
    }
    running.current = true;
    do {
      again.current = false;
      const asked = latest.current;
      try {
        const result = await call(kind, JSON.parse(asked) as Request);
        if (asked === latest.current) {
          setData(() => result);
          setFailure(null);
        } else again.current = true;
      } catch (error) {
        setFailure(asFailure(error));
      }
    } while (again.current);
    running.current = false;
  }, [kind]);

  useEffect(() => {
    if (connected && !paused) void load();
  }, [connected, paused, key, version, load]);

  const reload = useCallback(() => void load(), [load]);
  return { data, failure, reload };
}
