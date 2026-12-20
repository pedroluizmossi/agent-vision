import type {
  Bot,
  BotLink,
  BotLinkInput,
  Project,
} from "@/api";

/** Prefixo de todas as consultas do bot no cache do Query. */
export const BOTS_KEY = ["bots"] as const;

export const MAX_BOT_NAME = 40;
export const MAX_LINKS = 20;
export const MAX_GLOBS = 32;
const MAX_GLOB_BYTES = 200;

export type GlobError = "empty" | "tooLong" | "absolute" | "doubleStar";

/** Mesma regra de `validate_glob`: relativo à raiz, com `/`, e `**` ocupando um trecho inteiro. */
export function validateGlob(pattern: string): GlobError | null {
  const p = pattern.trim();
  if (p === "") return "empty";
  if (new TextEncoder().encode(p).length > MAX_GLOB_BYTES) return "tooLong";
  const parts = p.split("/");
  if (p.startsWith("/") || p.includes("\\") || parts.some((part) => part === "..")) return "absolute";
  if (parts.some((part) => part.includes("**") && part !== "**")) return "doubleStar";
  return null;
}

/** Um padrão por linha; linhas em branco ficam de fora. */
export function parseGlobs(text: string): string[] {
  return text.split("\n").map((line) => line.trim()).filter(Boolean);
}

export const formatGlobs = (globs: readonly string[]) => globs.join("\n");

export type LinkProblem =
  | { kind: "linkProjects" }
  | { kind: "linkCeiling" }
  | { kind: "tooManyGlobs" }
  | { kind: "glob"; pattern: string; error: GlobError };

/** O que impede salvar um vínculo, na ordem do editor. */
export function linkProblems(link: BotLinkInput): LinkProblem[] {
  const problems: LinkProblem[] = [];
  if (!link.from_project || !link.to_project) problems.push({ kind: "linkProjects" });
  if (link.ceiling === "full") problems.push({ kind: "linkCeiling" });
  if (link.read.length > MAX_GLOBS) problems.push({ kind: "tooManyGlobs" });
  for (const pattern of link.read) {
    const error = validateGlob(pattern);
    if (error) problems.push({ kind: "glob", pattern, error });
  }
  return problems;
}

/** Nome do bot vazio, longo demais ou repetido (sem diferenciar maiúsculas). `others`: os nomes dos outros bots. */
export function botNameProblem(name: string, others: readonly string[]): "name" | "nameTaken" | null {
  const trimmed = name.trim();
  if (trimmed === "" || [...trimmed].length > MAX_BOT_NAME) return "name";
  return others.some((other) => other.trim().toLowerCase() === trimmed.toLowerCase()) ? "nameTaken" : null;
}

export function emptyLink(): BotLinkInput {
  return {
    name: "",
    from_project: "",
    to_project: "",
    role: "",
    read: [],
    edit: "propose",
    ceiling: "edit",
    instructions: "",
  };
}

export function linkInputOf(link: BotLink): BotLinkInput {
  const { id, name, from_project, to_project, role, read, edit, ceiling, instructions } = link;
  return { id, name: name ?? "", from_project, to_project, role, read, edit, ceiling, instructions };
}

/**
 * O texto de um evento do histórico (`BotEvent.text`) é gravado pelo daemon em português: só aparece como
 * detalhe com o app em português; nos outros idiomas fica o rótulo traduzido do `kind`.
 */
export const showsEventText = (language: string) => /^pt(?:-|$)/i.test(language);

/** Nome do projeto pelo id; o que não está mais cadastrado aparece pelo começo do id. */
export function projectName(projects: readonly Pick<Project, "id" | "name">[] | undefined, id: string): string {
  return projects?.find((p) => p.id === id)?.name ?? id.slice(0, 8);
}

/** "api → docs (portal) · api → sdk": os vínculos numa linha. */
export function linksSummary(bot: Pick<Bot, "links">, projects: readonly Pick<Project, "id" | "name">[] | undefined): string {
  return bot.links
    .map((l) => `${projectName(projects, l.from_project)} → ${projectName(projects, l.to_project)}${l.role ? ` (${l.role})` : ""}`)
    .join(" · ");
}
