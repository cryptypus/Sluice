import { useCallback, useState, useSyncExternalStore } from "react";

export type Theme = "system" | "dark" | "light" | "dark-contrast" | "light-contrast";

/** Choices of this user that only concern the window. */
export interface Prefs {
  theme: Theme;
  density: "normal" | "compact";
  detailsWidth: number;
  /** Sorting per list: column, and whether the order is reversed. */
  sort: Record<string, { by: string; down: boolean }>;
  /** Filters per page. */
  filters: Record<string, string>;
}

const DEFAULTS: Prefs = {
  theme: "system",
  density: "normal",
  detailsWidth: 380,
  sort: {},
  filters: {},
};

function read(): Prefs {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem("prefs") ?? "{}") as Partial<Prefs>) };
  } catch {
    return DEFAULTS;
  }
}

let current = read();
const listeners = new Set<() => void>();
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");

function apply() {
  const root = document.documentElement;
  root.dataset.theme = current.theme === "system" ? (systemDark.matches ? "dark" : "light") : current.theme;
  root.dataset.density = current.density;
}

function changed() {
  apply();
  listeners.forEach((l) => l());
}

systemDark.addEventListener("change", changed);
// The popup and the main window share the same storage.
window.addEventListener("storage", () => {
  current = read();
  changed();
});
apply();

export function setPrefs(change: Partial<Prefs>) {
  current = { ...current, ...change };
  localStorage.setItem("prefs", JSON.stringify(current));
  changed();
}

export function getPrefs(): Prefs {
  return current;
}

export function usePrefs(): Prefs {
  return useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }, getPrefs);
}

/** Whether a media query matches now. */
export function useMedia(query: string): boolean {
  const [list] = useState(() => window.matchMedia(query));
  return useSyncExternalStore(
    (listener) => {
      list.addEventListener("change", listener);
      return () => {
        list.removeEventListener("change", listener);
      };
    },
    () => list.matches,
  );
}

/** One remembered filter of a page. */
export function useFilter<T extends string>(name: string, fallback: T): [T, (value: T) => void] {
  const { filters } = usePrefs();
  // Must stay the same function: commands and effects depend on it.
  const set = useCallback(
    (value: T) => {
      setPrefs({ filters: { ...getPrefs().filters, [name]: value } });
    },
    [name],
  );
  return [(filters[name] as T | undefined) ?? fallback, set];
}
