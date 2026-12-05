// Regras puras da tela de skills: agrupar por provider (a origem da importação), comparar as candidatas
// entre si e ler o cabeçalho do SKILL.md como o daemon lê (`skills::description_of`).

import type { Skill, SkillCandidate, SkillSource } from "@/api";
import type { Brand } from "@/lib/brands";
import { basename } from "@/lib/paths";

/** Grupo das skills criadas no agent-vision (sem origem). */
export const LOCAL_ORIGIN = "local";

/**
 * As origens que o daemon conhece, na ordem da tela, com a cor da marca. A origem é texto: uma que não
 * estiver aqui ainda aparece, no fim, com a cor neutra e o próprio id como nome.
 */
const KNOWN: { id: string; brand: Brand }[] = [
  { id: "claude", brand: "anthropic" },
  { id: "codex", brand: "openai" },
  { id: "omp", brand: "omp" },
  { id: "agents", brand: "other" },
];

export function originBrand(origin: string): Brand {
  return KNOWN.find((o) => o.id === origin)?.brand ?? "other";
}

/** Chave i18n do nome da origem, ou `null` para uma origem desconhecida (mostre o id). */
export function originLabelKey(origin: string): string | null {
  return origin === LOCAL_ORIGIN || KNOWN.some((o) => o.id === origin) ? `skills.origin.${origin}` : null;
}

function originRank(origin: string): number {
  if (origin === LOCAL_ORIGIN) return KNOWN.length + 1;
  const i = KNOWN.findIndex((o) => o.id === origin);
  return i === -1 ? KNOWN.length : i;
}

export type OriginGroup<T> = { origin: string; items: T[] };

/** Agrupa por origem, na ordem de `KNOWN`; desconhecidas depois e as criadas aqui no fim. */
export function groupByOrigin<T>(items: T[], originOf: (item: T) => string): OriginGroup<T>[] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const origin = originOf(item);
    groups.set(origin, [...(groups.get(origin) ?? []), item]);
  }
  return [...groups.entries()]
    .map(([origin, list]) => ({ origin, items: list }))
    .sort((a, b) => originRank(a.origin) - originRank(b.origin) || a.origin.localeCompare(b.origin));
}

export function skillOrigin(skill: Skill): string {
  return skill.source?.origin ?? LOCAL_ORIGIN;
}

/** Uma candidata é a mesma pasta de onde a skill da biblioteca veio. */
export function isSameSource(source: SkillSource | null | undefined, c: SkillCandidate): boolean {
  return !!source && source.origin === c.origin && source.path === c.path;
}

export type Twin = { candidate: SkillCandidate; identical: boolean };

/** As outras pastas com uma skill de mesmo nome (de outro provider, plugin ou projeto). */
export function twinsOf(c: SkillCandidate, all: SkillCandidate[]): Twin[] {
  return all
    .filter((o) => o.name === c.name && o.path !== c.path)
    .map((o) => ({ candidate: o, identical: o.hash !== "" && o.hash === c.hash }));
}

/** O nome da pasta da skill na CLI: é o nome que o daemon procura para importar de novo. */
export function sourceName(source: SkillSource): string {
  return basename(source.path);
}

/** Nomes repetidos entre as escolhas (duas importações iriam para a mesma skill). */
export function repeatedTargets(targets: string[]): string[] {
  const seen = new Set<string>();
  const repeated = new Set<string>();
  for (const name of targets) {
    if (seen.has(name)) repeated.add(name);
    seen.add(name);
  }
  return [...repeated];
}

const NAME = /^[a-z0-9][a-z0-9._-]{0,63}$/;

/** Mesmo formato de `skills::valid_name` no core. */
export function validSkillName(name: string): boolean {
  return NAME.test(name);
}

export type SkillHeader = { header: boolean; name: string | null; description: string };

/** O cabeçalho do SKILL.md (`name` e `description` entre as linhas `---`), como o daemon lê. */
export function parseSkillHeader(text: string): SkillHeader {
  const lines = text.split(/\r?\n/);
  if (lines[0]?.trim() !== "---") return { header: false, name: null, description: "" };
  let name: string | null = null;
  let description = "";
  let inDescription = false;
  for (const line of lines.slice(1)) {
    if (line.trim() === "---") break;
    if (line.startsWith("description:")) {
      const value = line.slice("description:".length).trim();
      inDescription = true;
      if (!["|", ">", "|-", ">-", ""].includes(value)) description = value.replace(/^["']+|["']+$/g, "");
      continue;
    }
    if (inDescription) {
      if (/^[ \t]/.test(line)) {
        description = description ? `${description} ${line.trim()}` : line.trim();
        continue;
      }
      inDescription = false;
    }
    if (line.startsWith("name:")) name = line.slice("name:".length).trim().replace(/^["']+|["']+$/g, "") || null;
  }
  return { header: true, name, description };
}

export type HeaderWarning = "no_header" | "no_description" | "name_mismatch";

/** O que falta ou destoa no cabeçalho de uma skill chamada `folder`. */
export function headerWarnings(text: string, folder: string): HeaderWarning[] {
  const head = parseSkillHeader(text);
  if (!head.header) return ["no_header"];
  const out: HeaderWarning[] = [];
  if (!head.description) out.push("no_description");
  if (folder && head.name && head.name !== folder) out.push("name_mismatch");
  return out;
}
