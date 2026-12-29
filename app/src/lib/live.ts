/** Data that changes all the time and is asked for only while it is seen. */
import { useEffect, useMemo, useState } from "react";
import type { Speed } from "../types/Speed";
import type { Summary } from "../types/Summary";
import type { Range } from "./charts";
import { HOUR, midnight } from "./charts";
import { call, useData, useWorld } from "./service";

/** Calls `work` now and again while the window can be seen. */
export function useEvery(ms: number, work: () => void, on = true) {
  useEffect(() => {
    if (!on) return;
    const timer = setInterval(() => {
      if (!document.hidden) work();
    }, ms);
    return () => {
      clearInterval(timer);
    };
  }, [ms, work, on]);
}

/** How fast data moves. The same object is kept while nothing changes. */
export function useSpeed(ms: number): Speed | null {
  const { link } = useWorld();
  const connected = link.state === "connected";
  const [speed, setSpeed] = useState<Speed | null>(null);
  const load = useMemo(() => {
    let running = false;
    let last = "";
    return () => {
      if (running) return;
      running = true;
      call("speed", { cmd: "speed", args: {} })
        .then((s) => {
          const text = JSON.stringify(s);
          if (text !== last) setSpeed(s);
          last = text;
        })
        // The line at the top already says that the service is gone.
        .catch(() => undefined)
        .finally(() => {
          running = false;
        });
    };
  }, []);
  useEffect(() => {
    if (connected) load();
  }, [connected, load]);
  useEvery(ms, load, connected);
  // Old numbers would look as if something still counted.
  return connected ? speed : null;
}

/** Sums for the charts, by the hour, so that days can be cut in local time. */
export function useSummary(range: Range, program: number | null = null): Summary | null {
  const since = midnight(Number(range) - 1);
  const { data, reload } = useData("summary", { cmd: "summary", args: { since, step_minutes: HOUR / 60_000, program } }, ["rules"]);
  useEvery(10_000, reload);
  return data;
}
