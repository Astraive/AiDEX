// How a space looks: the icons and colors it can have, by the names the daemon saves.
import type { ComponentType } from "react";
import {
  ActivityIcon,
  BoxIcon,
  ChatIcon,
  CircleDollarIcon,
  ClipboardCheckIcon,
  ClockIcon,
  CloudIcon,
  CodeIcon,
  DatabaseIcon,
  FileTextIcon,
  FlaskIcon,
  FolderIcon,
  GlobeIcon,
  HomeIcon,
  ImageIcon,
  LayersIcon,
  LightbulbIcon,
  PaletteIcon,
  PuzzleIcon,
  SparklesIcon,
  StarIcon,
  TerminalIcon,
  UsersIcon,
  ZapIcon,
  type IconProps,
} from "../../icons";

/** In the order the picker shows them. A name that was saved once must stay, or its spaces lose their icon. */
export const SPACE_ICONS: Readonly<Record<string, { label: string; Icon: ComponentType<IconProps> }>> = {
  layers: { label: "Layers", Icon: LayersIcon },
  folder: { label: "Folder", Icon: FolderIcon },
  document: { label: "Document", Icon: FileTextIcon },
  checklist: { label: "Checklist", Icon: ClipboardCheckIcon },
  idea: { label: "Idea", Icon: LightbulbIcon },
  flask: { label: "Research", Icon: FlaskIcon },
  sparkles: { label: "Sparkles", Icon: SparklesIcon },
  star: { label: "Star", Icon: StarIcon },
  bolt: { label: "Bolt", Icon: ZapIcon },
  activity: { label: "Activity", Icon: ActivityIcon },
  chat: { label: "Chat", Icon: ChatIcon },
  people: { label: "People", Icon: UsersIcon },
  home: { label: "Home", Icon: HomeIcon },
  clock: { label: "Clock", Icon: ClockIcon },
  money: { label: "Money", Icon: CircleDollarIcon },
  globe: { label: "Globe", Icon: GlobeIcon },
  cloud: { label: "Cloud", Icon: CloudIcon },
  code: { label: "Code", Icon: CodeIcon },
  terminal: { label: "Terminal", Icon: TerminalIcon },
  database: { label: "Database", Icon: DatabaseIcon },
  box: { label: "Box", Icon: BoxIcon },
  puzzle: { label: "Puzzle", Icon: PuzzleIcon },
  palette: { label: "Palette", Icon: PaletteIcon },
  image: { label: "Picture", Icon: ImageIcon },
};

/** The colors the daemon accepts, drawn from the theme so that they fit it. */
export const SPACE_COLORS: Readonly<Record<string, { label: string; css: string }>> = {
  accent: { label: "App color", css: "var(--aidex-color-accent-text)" },
  "chart-1": { label: "Blue", css: "var(--aidex-chart-1)" },
  "chart-2": { label: "Orange", css: "var(--aidex-chart-2)" },
  "chart-3": { label: "Teal", css: "var(--aidex-chart-3)" },
  "chart-4": { label: "Amber", css: "var(--aidex-chart-4)" },
  "chart-5": { label: "Pink", css: "var(--aidex-chart-5)" },
  "chart-6": { label: "Green", css: "var(--aidex-chart-6)" },
};

export type SpaceLook = {
  /** A name in `SPACE_ICONS`; one from another build is drawn as layers. */
  icon: string;
  /** A name in `SPACE_COLORS`. */
  color: string;
};

export const spaceIconOf = (icon: string): ComponentType<IconProps> => SPACE_ICONS[icon]?.Icon ?? LayersIcon;
export const spaceColorOf = (color: string): string => (SPACE_COLORS[color] ?? SPACE_COLORS.accent).css;
