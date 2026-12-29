import type { LucideIcon } from "lucide-react";
import {
  Activity,
  AppWindow,
  ArchiveRestore,
  ArrowDownLeft,
  ArrowLeftRight,
  ArrowUpRight,
  BadgeCheck,
  Ban,
  BookX,
  Cable,
  Camera,
  Check,
  ChartColumn,
  CircleCheck,
  CircleDashed,
  CircleOff,
  CircleQuestionMark,
  Copy,
  Eraser,
  FileDiff,
  FileInput,
  FileOutput,
  FileSearch,
  FlaskConical,
  Folder,
  FolderSearch,
  History,
  Gauge,
  Globe,
  Hourglass,
  Keyboard,
  LayoutGrid,
  List,
  ListChecks,
  ListMinus,
  ListX,
  MapPin,
  OctagonMinus,
  Pause,
  Pencil,
  Play,
  Plus,
  Power,
  RotateCw,
  Rows3,
  ScrollText,
  Search,
  SlidersHorizontal,
  StepForward,
  StickyNote,
  Table2,
  Timer,
  Trash2,
  TriangleAlert,
  Undo2,
} from "lucide-react";
import { memo } from "react";

/** Every icon by what it means. One meaning has one icon, everywhere. */
const ICONS = {
  // Pages and views
  overview: Gauge,
  table: Table2,
  programs: LayoutGrid,
  activity: Activity,
  rules: ListChecks,
  settings: SlidersHorizontal,
  live: Cable,
  history: History,
  usage: ChartColumn,
  changes: FileDiff,
  profile: MapPin,
  blocklist: BookX,
  snapshot: Camera,
  // What happens to a program
  all: List,
  allow: CircleCheck,
  block: Ban,
  ask: CircleQuestionMark,
  none: CircleDashed,
  hour: Timer,
  once: StepForward,
  waits: Hourglass,
  // Modes that are not one of the above
  chosen: ListX,
  strict: OctagonMinus,
  off: CircleOff,
  // Directions
  out: ArrowUpRight,
  in: ArrowDownLeft,
  both: ArrowLeftRight,
  // Actions
  add: Plus,
  edit: Pencil,
  delete: Trash2,
  unset: Eraser,
  forget: ListMinus,
  switch: Power,
  restore: ArchiveRestore,
  undo: Undo2,
  pause: Pause,
  resume: Play,
  restart: RotateCw,
  test: FlaskConical,
  note: StickyNote,
  group: Folder,
  reveal: FolderSearch,
  file: FileSearch,
  copy: Copy,
  import: FileInput,
  export: FileOutput,
  log: ScrollText,
  search: Search,
  keyboard: Keyboard,
  density: Rows3,
  // States
  done: Check,
  problem: TriangleAlert,
  signed: BadgeCheck,
  program: AppWindow,
  address: Globe,
} satisfies Record<string, LucideIcon>;

export type IconName = keyof typeof ICONS;

/** Decoration only: words always stand beside it, or name its button. */
export const Icon = memo(function Icon({ name, size = 14, className = "" }: { name: IconName; size?: number; className?: string }) {
  const Shape = ICONS[name];
  return <Shape aria-hidden size={size} strokeWidth={size > 20 ? 1.25 : 1.75} className={`shrink-0 ${className}`} />;
});

/** An icon and the words it belongs to, in one line. */
export function Labelled({ icon, className = "", children }: { icon: IconName; className?: string; children: React.ReactNode }) {
  return (
    <span className={`flex min-w-0 items-center gap-1.5 ${className}`}>
      <Icon name={icon} />
      <span className="truncate">{children}</span>
    </span>
  );
}

/** The gate of the app icon, without its background. */
export function Mark({ className = "" }: { className?: string }) {
  return (
    <svg viewBox="128 192 768 640" aria-hidden className={`shrink-0 ${className}`}>
      <path fill="currentColor" d="M128 448H384V576H128ZM640 448H896V576H640Z" />
      <path fill="var(--accent)" d="M448 192H576V832H448Z" />
    </svg>
  );
}
