import { X } from "lucide-react";
import type { TimesId, When } from "../lib/rules";
import { between, TIMES, timesId, weekOf } from "../lib/rules";
import { DAYS, minutes } from "../lib/words";
import type { DataLimit } from "../types/DataLimit";
import type { Per } from "../types/Per";
import type { Schedule } from "../types/Schedule";
import { Button, Checkbox, Choices, IconButton, Select, TextInput } from "./controls";

const toMinutes = (time: string) => {
  const [h = 0, m = 0] = time.split(":").map(Number);
  return h * 60 + m;
};

/** The hours of a week that are covered. */
export function Week({ times }: { times: Schedule[] }) {
  const week = weekOf(times);
  return (
    <div aria-hidden className="grid grid-cols-[2rem_repeat(24,minmax(0,1fr))] gap-px text-sm text-quiet">
      {week.map((row, d) => [
        <span key={`n${d}`} className="self-center leading-none">
          {DAYS[d]}
        </span>,
        ...row.map((on, h) => <span key={`${d}-${h}`} className={`h-3 rounded-xs ${on ? "bg-accent" : "bg-hover"}`} />),
      ])}
      <span />
      {Array.from({ length: 24 }, (_, h) => (
        <span key={h} className="numbers overflow-visible whitespace-nowrap">
          {h % 6 === 0 ? h : ""}
        </span>
      ))}
    </div>
  );
}

function TimeRow({ time: s, n, onChange, onRemove }: { time: Schedule; n: number; onChange: (s: Schedule) => void; onRemove?: () => void }) {
  const field = (name: string, value: number, set: (m: number) => void) => (
    <TextInput
      type="time"
      required
      aria-label={`${name}, time ${n}`}
      className="numbers px-2"
      value={minutes(value % 1440)}
      onChange={(e) => {
        if (e.target.value) set(toMinutes(e.target.value));
      }}
    />
  );
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div role="group" aria-label={`Days, time ${n}`} className="flex gap-0.5 rounded border border-line bg-panel p-0.5">
        {DAYS.map((d, i) => {
          const on = (s.days & (1 << i)) !== 0;
          return (
            <button
              key={d}
              type="button"
              aria-pressed={on}
              className={`h-7 rounded-sm px-1.5 ${on ? "bg-selected font-semibold" : "text-quiet hover:bg-hover hover:text-text"}`}
              onClick={() => {
                onChange({ ...s, days: s.days ^ (1 << i) });
              }}
            >
              {d}
            </button>
          );
        })}
      </div>
      {field("From", s.from, (m) => {
        onChange(between(s, m, s.to));
      })}
      <span className="text-quiet">to</span>
      {field("To", s.to, (m) => {
        onChange(between(s, s.from, m));
      })}
      {s.from > s.to && s.to > 0 && <span className="text-quiet">next day</span>}
      {s.from === 0 && s.to === 1440 && <span className="text-quiet">all day</span>}
      {onRemove && (
        <IconButton name={`Remove time ${n}`} onClick={onRemove}>
          <X size={14} aria-hidden />
        </IconButton>
      )}
    </div>
  );
}

const UNITS = { MB: 1e6, GB: 1e9 } as const;

function Limit({ limit, onChange }: { limit: DataLimit; onChange: (l: DataLimit) => void }) {
  const unit = limit.bytes % UNITS.GB === 0 && limit.bytes > 0 ? "GB" : "MB";
  return (
    <div className="flex flex-wrap items-center gap-2 pl-7">
      <TextInput
        type="number"
        min={1}
        step="any"
        required
        aria-label="Amount of data"
        className="numbers w-24"
        value={limit.bytes / UNITS[unit] || ""}
        onChange={(e) => {
          onChange({ ...limit, bytes: Math.round(Number(e.target.value) * UNITS[unit]) });
        }}
      />
      <Select
        aria-label="Unit"
        value={unit}
        onChange={(e) => {
          onChange({ ...limit, bytes: Math.round((limit.bytes / UNITS[unit]) * UNITS[e.target.value as keyof typeof UNITS]) });
        }}
      >
        <option>MB</option>
        <option>GB</option>
      </Select>
      <Select
        aria-label="Counted per"
        value={limit.per}
        onChange={(e) => {
          onChange({ ...limit, per: e.target.value as Per });
        }}
      >
        <option value="day">per day</option>
        <option value="week">per week</option>
        <option value="month">per month</option>
      </Select>
    </div>
  );
}

/** Chooses times and a data limit. */
export function WhenEditor({ value, onChange, limits = true, week = true }: { value: When; onChange: (w: When) => void; limits?: boolean; week?: boolean }) {
  const { times, limit } = value;
  const set = (t: Schedule[]) => {
    onChange({ ...value, times: t });
  };
  return (
    <div className="flex flex-col gap-3">
      <Choices<TimesId>
        label="Times"
        value={timesId(times)}
        choices={[...TIMES.map((t) => ({ id: t.id, name: t.name })), { id: "own", name: "Own times" }]}
        onChange={(id) => {
          const ready = TIMES.find((t) => t.id === id);
          // Own times begin as something close, not as nothing.
          set(ready ? [...ready.times] : [{ days: 127, from: 480, to: 1200 }]);
        }}
      />
      {times.length > 0 && (
        <>
          {times.map((t, i) => (
            <TimeRow
              key={i}
              n={i + 1}
              time={t}
              onChange={(s) => {
                set(times.map((x, j) => (j === i ? s : x)));
              }}
              onRemove={
                times.length > 1
                  ? () => {
                      set(times.filter((_, j) => j !== i));
                    }
                  : undefined
              }
            />
          ))}
          <Button
            icon="add"
            className="self-start"
            disabled={times.length > 20}
            onClick={() => {
              set([...times, { days: 0b110_0000, from: 600, to: 720 }]);
            }}
          >
            Add another time
          </Button>
          {week && <Week times={times} />}
        </>
      )}
      {limits && (
        <>
          <Checkbox
            label="Only after the program has used a certain amount of data"
            hint="Sent and received together. It can connect until then."
            checked={limit !== null}
            onChange={(on) => {
              onChange({ ...value, limit: on ? { bytes: 5e9, per: "day" } : null });
            }}
          />
          {limit && (
            <Limit
              limit={limit}
              onChange={(l) => {
                onChange({ ...value, limit: l });
              }}
            />
          )}
        </>
      )}
    </div>
  );
}
