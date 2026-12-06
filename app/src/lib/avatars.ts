// Avatares de presets e bots (`Avatar` do core). As artes são SVGs do app, embutidas no HTML para o fundo seguir o
// tema: o retângulo de fundo pinta com `currentColor`, e a cor vem do matiz da arte (`styles/avatars.css`).
import type { LucideIcon } from "lucide-react";
import {
  BookOpenIcon,
  BotIcon,
  BrainIcon,
  BugIcon,
  CalendarClockIcon,
  ChartLineIcon,
  CodeIcon,
  CompassIcon,
  DatabaseIcon,
  FileTextIcon,
  FlaskConicalIcon,
  GitPullRequestIcon,
  GlobeIcon,
  HammerIcon,
  HeartIcon,
  LayersIcon,
  LeafIcon,
  LightbulbIcon,
  MegaphoneIcon,
  PaletteIcon,
  PuzzleIcon,
  RocketIcon,
  SearchIcon,
  ShieldCheckIcon,
  SparklesIcon,
  StarIcon,
  TelescopeIcon,
  TerminalIcon,
  WrenchIcon,
  ZapIcon,
} from "lucide-react";
import type { Avatar } from "@/api";
import { nameHash } from "./project-color";

export interface AvatarArt {
  id: string;
  /** Matiz (oklch) do fundo. */
  hue: number;
}

/** As artes, na ordem do seletor. O id é o nome do arquivo em `assets/avatars/` e a chave `avatar.art.<id>`. */
export const AVATAR_ART: readonly AvatarArt[] = [
  { id: "owl", hue: 70 },
  { id: "robot", hue: 230 },
  { id: "fox", hue: 40 },
  { id: "octopus", hue: 300 },
  { id: "rocket", hue: 250 },
  { id: "bulb", hue: 95 },
  { id: "book", hue: 175 },
  { id: "shield", hue: 220 },
  { id: "lens", hue: 200 },
  { id: "gear", hue: 265 },
  { id: "comet", hue: 285 },
  { id: "sprout", hue: 135 },
  { id: "cat", hue: 320 },
  { id: "bee", hue: 85 },
  { id: "whale", hue: 210 },
  { id: "crystal", hue: 190 },
  { id: "turtle", hue: 150 },
  { id: "compass", hue: 60 },
  { id: "planet", hue: 20 },
  { id: "bolt", hue: 270 },
];

const SOURCES = import.meta.glob<string>("../assets/avatars/*.svg", { query: "?raw", import: "default", eager: true });

/** O SVG de uma arte (texto, do próprio app), ou `undefined` se o id não existe nesta versão. */
export function artSvg(id: string): string | undefined {
  return SOURCES[`../assets/avatars/${id}.svg`];
}

/** Ícones do lucide que o usuário pode escolher; a chave é o id guardado no avatar. */
export const AVATAR_ICONS: Readonly<Record<string, LucideIcon>> = {
  bot: BotIcon,
  sparkles: SparklesIcon,
  brain: BrainIcon,
  code: CodeIcon,
  terminal: TerminalIcon,
  "git-pull-request": GitPullRequestIcon,
  bug: BugIcon,
  wrench: WrenchIcon,
  hammer: HammerIcon,
  search: SearchIcon,
  telescope: TelescopeIcon,
  "flask-conical": FlaskConicalIcon,
  "book-open": BookOpenIcon,
  "file-text": FileTextIcon,
  "shield-check": ShieldCheckIcon,
  rocket: RocketIcon,
  zap: ZapIcon,
  lightbulb: LightbulbIcon,
  compass: CompassIcon,
  globe: GlobeIcon,
  database: DatabaseIcon,
  layers: LayersIcon,
  "chart-line": ChartLineIcon,
  "calendar-clock": CalendarClockIcon,
  megaphone: MegaphoneIcon,
  palette: PaletteIcon,
  puzzle: PuzzleIcon,
  leaf: LeafIcon,
  heart: HeartIcon,
  star: StarIcon,
};

/**
 * Cores do avatar de ícone: o matiz (oklch) de cada nome. Fundo e ícone saem dele em `styles/avatars.css`, num tom
 * claro ou escuro conforme o modo do tema. `slate` é quase neutro.
 */
export const AVATAR_COLORS: Readonly<Record<string, number>> = {
  slate: 260,
  blue: 255,
  sky: 225,
  teal: 190,
  green: 150,
  lime: 125,
  yellow: 95,
  amber: 70,
  orange: 45,
  red: 25,
  pink: 350,
  purple: 310,
  violet: 285,
};

export const AVATAR_COLOR_NAMES = Object.keys(AVATAR_COLORS);
export const AVATAR_ICON_NAMES = Object.keys(AVATAR_ICONS);

/** A arte de quem não escolheu avatar: tirada do nome, sempre a mesma para o mesmo nome. */
export function defaultAvatar(name: string): Extract<Avatar, { kind: "art" }> {
  const art = AVATAR_ART[nameHash(name.trim().toLowerCase()) % AVATAR_ART.length]!;
  return { kind: "art", id: art.id };
}

/** O avatar que se mostra: o escolhido, se o app o conhece, senão a arte padrão do nome. Imagem passa sempre. */
export function shownAvatar(avatar: Avatar | null | undefined, name: string): Avatar {
  if (!avatar) return defaultAvatar(name);
  if (avatar.kind === "art" && !artSvg(avatar.id)) return defaultAvatar(name);
  // `hasOwn`: um nome como `constructor` (o daemon aceita qualquer slug) não pode cair no protótipo do objeto.
  if (avatar.kind === "icon" && (!Object.hasOwn(AVATAR_ICONS, avatar.icon) || !Object.hasOwn(AVATAR_COLORS, avatar.color))) {
    return defaultAvatar(name);
  }
  return avatar;
}

/** Matiz da arte, ou o da cor do ícone. */
export function avatarHue(avatar: Avatar): number {
  if (avatar.kind === "art") return AVATAR_ART.find((a) => a.id === avatar.id)?.hue ?? 260;
  if (avatar.kind === "icon") return Object.hasOwn(AVATAR_COLORS, avatar.color) ? AVATAR_COLORS[avatar.color]! : 260;
  return 260;
}

/** Tipos e tamanho que o daemon aceita em `POST /api/avatars`. */
export const AVATAR_UPLOAD_TYPES = ["image/png", "image/jpeg", "image/webp"];
export const AVATAR_UPLOAD_MAX_BYTES = 1 << 20;

export function sameAvatar(a: Avatar | null | undefined, b: Avatar | null | undefined): boolean {
  return JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
}
