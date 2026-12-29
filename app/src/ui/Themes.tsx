import type { Theme } from "../lib/prefs";

const THEMES: { id: Theme; name: string }[] = [
  { id: "system", name: "As in Windows" },
  { id: "dark", name: "Dark" },
  { id: "light", name: "Light" },
  { id: "dark-contrast", name: "Dark, high contrast" },
  { id: "light-contrast", name: "Light, high contrast" },
];

/** A small window in the colours of a theme. */
function Preview({ theme, half = false }: { theme: Exclude<Theme, "system">; half?: boolean }) {
  return (
    <svg data-theme={theme} viewBox={half ? "48 0 48 56" : "0 0 96 56"} preserveAspectRatio="none" aria-hidden className={`block h-14 ${half ? "w-1/2" : "w-full"}`}>
      <path fill="var(--bg)" d="M0 0H96V56H0Z" />
      <path fill="var(--border)" d="M0 12H96V13H0Z" />
      <path fill="var(--accent)" d="M8 11H26V13H8Z" />
      <path fill="var(--text)" d="M8 5H26V7H8ZM8 21H40V23H8ZM8 32H34V34H8ZM8 43H44V45H8Z" />
      <path fill="var(--quiet)" d="M56 21H88V23H56ZM56 43H88V45H56Z" />
      <path fill="var(--blocked)" d="M56 32H76V34H56Z" />
    </svg>
  );
}

export function Themes({ value, onChange }: { value: Theme; onChange: (theme: Theme) => void }) {
  return (
    <fieldset>
      <legend className="pb-1 text-quiet">Colours</legend>
      <div className="flex flex-wrap gap-3">
        {THEMES.map((t) => (
          <label key={t.id} className="relative flex w-27 flex-col gap-1">
            <input
              type="radio"
              name="theme"
              className="peer absolute inset-0 opacity-0"
              checked={value === t.id}
              onChange={() => {
                onChange(t.id);
              }}
            />
            <span className="flex overflow-hidden rounded border border-line peer-checked:outline-2 peer-checked:outline-offset-1 peer-checked:outline-accent peer-focus-visible:outline-2 peer-focus-visible:outline-offset-3 peer-focus-visible:outline-text">
              {t.id === "system" ? (
                <>
                  <Preview theme="dark" half />
                  <Preview theme="light" half />
                </>
              ) : (
                <Preview theme={t.id} />
              )}
            </span>
            <span className="text-sm peer-checked:font-semibold">{t.name}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
