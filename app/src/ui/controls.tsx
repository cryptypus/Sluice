import type { ButtonHTMLAttributes, InputHTMLAttributes, ReactNode, SelectHTMLAttributes } from "react";
import { useId } from "react";
import { showKeys } from "../lib/commands";
import type { IconName } from "./icons";
import { Icon } from "./icons";

const control = "h-(--control) shrink-0 rounded border px-3";
const plain = "border-line bg-panel disabled:text-quiet";

/** `primary` marks the one thing that most people come to a page for. */
export function Button({ icon, primary = false, className = "", children, ...rest }: { icon?: IconName; primary?: boolean } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      className={`${control} inline-flex items-center justify-center gap-2 whitespace-nowrap ${
        primary ? "border-accent bg-accent font-semibold text-bg enabled:hover:opacity-90" : `${plain} enabled:hover:bg-hover enabled:active:bg-selected`
      } ${className}`}
      {...rest}
    >
      {icon && <Icon name={icon} className={primary ? "" : "text-quiet"} />}
      {children}
    </button>
  );
}

/** A button that is only an icon. Its name is read out and shown on hover. */
export function IconButton({ name, className = "", ...rest }: { name: string } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      aria-label={name}
      title={name}
      className={`inline-flex size-(--control) shrink-0 items-center justify-center rounded text-quiet hover:bg-hover hover:text-text ${className}`}
      {...rest}
    />
  );
}

export function TextInput({ className = "", ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return <input type="text" spellCheck={false} className={`${control} ${plain} min-w-0 placeholder:text-quiet ${className}`} {...rest} />;
}

export function Select({ className = "", ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return <select className={`${control} ${plain} min-w-0 pr-1 pl-2 ${className}`} {...rest} />;
}

/** A label above its control, with an optional hint or error below. */
export function Field({ label, hint, error, children }: { label: string; hint?: string; error?: string | null; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <label htmlFor={id} className="text-quiet">
        {label}
      </label>
      {children(id)}
      {error ? <p className="text-blocked">{error}</p> : hint ? <p className="text-sm text-quiet">{hint}</p> : null}
    </div>
  );
}

export interface Choice<T extends string> {
  id: T;
  name: string;
  icon?: IconName;
  /** How many rows this choice shows. */
  count?: number;
  disabled?: boolean;
}

/** One choice out of a few, side by side. Arrow keys move, as in any radio group. */
export function Choices<T extends string>({ label, value, choices, onChange }: { label: string; value: T; choices: Choice<T>[]; onChange: (value: T) => void }) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex h-(--control) w-fit max-w-full shrink-0 gap-0.5 rounded border border-line bg-panel p-0.5">
      {choices.map((c) => (
        <label
          key={c.id}
          className={`relative flex min-w-0 items-center gap-1.5 rounded-sm px-2.5 whitespace-nowrap ${
            value === c.id ? "bg-selected font-semibold" : c.disabled ? "text-quiet line-through" : "text-quiet hover:bg-hover hover:text-text"
          } has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-accent`}
        >
          <input
            type="radio"
            className="absolute inset-0 opacity-0"
            name={name}
            checked={value === c.id}
            disabled={c.disabled}
            onChange={() => {
              onChange(c.id);
            }}
          />
          {c.icon && <Icon name={c.icon} className={`max-[34rem]:hidden ${value === c.id ? "" : "text-quiet"}`} />}
          <span className="truncate">{c.name}</span>
          {c.count !== undefined && (
            <span aria-hidden className="numbers font-normal text-quiet max-[34rem]:hidden">
              {c.count}
            </span>
          )}
        </label>
      ))}
    </div>
  );
}

/** The views of a page. The same as `Choices`, but it looks like tabs. */
export function Tabs<T extends string>({ value, choices, onChange }: { value: T; choices: Choice<T>[]; onChange: (value: T) => void }) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label="View" className="flex min-w-0 gap-5 self-stretch max-[34rem]:gap-3">
      {choices.map((c) => (
        <label
          key={c.id}
          className={`relative flex min-w-0 items-center gap-1.5 rounded whitespace-nowrap has-focus-visible:outline-2 has-focus-visible:outline-accent ${
            value === c.id ? "font-semibold after:absolute after:inset-x-0 after:-bottom-px after:h-0.5 after:bg-accent" : "text-quiet hover:text-text"
          }`}
        >
          <input
            type="radio"
            className="absolute inset-0 opacity-0"
            name={name}
            checked={value === c.id}
            onChange={() => {
              onChange(c.id);
            }}
          />
          {c.icon && <Icon name={c.icon} className="max-[52rem]:hidden" />}
          <span className="truncate">{c.name}</span>
        </label>
      ))}
    </div>
  );
}

/** The top of a page with views: the views left, what can be done right. */
export function TabBar({ tabs, children }: { tabs: ReactNode; children?: ReactNode }) {
  return (
    <div className="mx-5 flex min-h-11 shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line max-[34rem]:mx-3">
      <div className="flex h-11 min-w-0 flex-1 items-center max-[34rem]:basis-full">{tabs}</div>
      {children && <div className="flex flex-wrap gap-2 py-1">{children}</div>}
    </div>
  );
}

/** Filters above a list. */
export function Filters({ children }: { children: ReactNode }) {
  return <div className="flex min-h-12 shrink-0 flex-wrap items-center gap-2 px-5 py-2 max-[34rem]:px-3">{children}</div>;
}

export function Checkbox({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex items-start gap-3">
      <input
        type="checkbox"
        className="mt-0.5 size-4 shrink-0 accent-accent"
        checked={checked}
        onChange={(e) => {
          onChange(e.target.checked);
        }}
      />
      <span>
        {label}
        {hint && <span className="block text-quiet">{hint}</span>}
      </span>
    </label>
  );
}

/** What an empty page or list says. */
export function Empty({ icon, children }: { icon?: IconName; children: ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-3 px-4 py-12 text-center text-quiet">
      {icon && <Icon name={icon} size={32} />}
      <p className="max-w-100 whitespace-normal">{children}</p>
    </div>
  );
}

/** A shortcut, drawn as keys. */
export function Keys({ keys }: { keys: string }) {
  return (
    <span className="flex shrink-0 gap-1">
      {showKeys(keys)
        .split("+")
        .map((k) => (
          <kbd key={k} className="min-w-5 rounded border border-line bg-bg px-1 text-center font-sans text-sm text-quiet">
            {k}
          </kbd>
        ))}
    </span>
  );
}
