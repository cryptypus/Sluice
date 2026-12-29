import { useSyncExternalStore } from "react";

/** The one short message at the bottom of the window. */
export interface Message {
  id: number;
  text: string;
  failed?: boolean;
  undo?: boolean;
}

let message: Message | null = null;
let timer: number | undefined;
let next = 1;
const listeners = new Set<() => void>();

export function say(m: Omit<Message, "id">) {
  message = { ...m, id: next++ };
  window.clearTimeout(timer);
  // Errors stay until they are closed. The rest leaves time to read and undo.
  if (!m.failed) timer = window.setTimeout(clearMessage, 8000);
  listeners.forEach((l) => l());
}

export function clearMessage() {
  message = null;
  listeners.forEach((l) => l());
}

export function useMessage(): Message | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => message,
  );
}
