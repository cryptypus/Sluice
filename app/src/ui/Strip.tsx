import { memo } from "react";
import { describeStrip } from "../lib/words";

const W = 3;
const H = 16;

/**
 * The last 60 minutes of a program. Traffic is a line. A blocked minute is a
 * gap in it with a mark on both sides, so it can be read without colour.
 */
export const Strip = memo(function Strip({ strip, wide = false }: { strip: string; wide?: boolean }) {
  const lines: string[] = [];
  const quiet: string[] = [];
  const gaps: number[] = [];
  // Runs of equal minutes become one piece of line. A blocked minute has none,
  // so the row behind it shows through.
  for (let i = 0; i < 60; ) {
    const kind = strip[i] ?? "0";
    let end = i + 1;
    while (end < 60 && (strip[end] ?? "0") === kind) end++;
    if (kind === "2" || kind === "3") for (let m = i; m < end; m++) gaps.push(m);
    else (kind === "1" ? lines : quiet).push(`M${i * W} ${H / 2}H${end * W}`);
    i = end;
  }
  return (
    <svg
      role="img"
      aria-label={describeStrip(strip)}
      viewBox={`0 0 ${60 * W} ${H}`}
      preserveAspectRatio="none"
      className={`strip block h-4 ${wide ? "w-full" : "w-45"}`}
    >
      <path d={quiet.join("")} stroke="var(--border)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
      <path d={lines.join("")} stroke="var(--text)" strokeWidth="2" vectorEffect="non-scaling-stroke" />
      {gaps.map((i) => (
        <path key={i} d={`M${i * W + 0.25} 3V13M${i * W + W - 0.25} 3V13`} stroke="var(--blocked)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
      ))}
    </svg>
  );
});
