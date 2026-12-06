// Bot de documentação (ADR 0033): regras puras do app. A validação dos vínculos repete a do daemon
// (`validate_glob` em `crates/core/src/docbot/evidence.rs` e `Manager::save_bot`) só para avisar antes de
// salvar; quem decide é o daemon.
import type {
  Analysis,
  Bot,
  BotEventKind,
  BotInput,
  BotLink,
  BotLinkInput,
  Citation,
  CoverageState,
  DocRequest,
  GapState,
  Project,
  PullRef,
  RequestState,
  Verdict,
} from "@/api";

/** Prefixo de todas as consultas do bot no cache do Query. */
export const BOTS_KEY = ["bots"] as const;

/** O `kind` do job da análise (rotas `POST /bots/{id}/requests` e `/bot-requests/{id}/analyze`). */
export const ANALYSIS_JOB = "docbot_analysis";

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

export type LinkField = "read" | "surface";

export type BotProblem =
  | { kind: "name" }
  | { kind: "nameTaken" }
  | { kind: "tooManyLinks" }
  | { kind: "linkProjects"; link: number }
  | { kind: "linkRepeated"; link: number }
  | { kind: "linkCeiling"; link: number }
  | { kind: "tooManyGlobs"; link: number; field: LinkField }
  | { kind: "glob"; link: number; field: LinkField; pattern: string; error: GlobError };

/** O que impede salvar, na ordem da tela. `others`: os nomes dos outros bots. */
export function botProblems(input: BotInput, others: readonly string[]): BotProblem[] {
  const problems: BotProblem[] = [];
  const name = input.name.trim();
  if (name === "" || [...name].length > MAX_BOT_NAME) problems.push({ kind: "name" });
  else if (others.some((other) => other.trim().toLowerCase() === name.toLowerCase())) problems.push({ kind: "nameTaken" });
  if (input.links.length > MAX_LINKS) problems.push({ kind: "tooManyLinks" });
  const pairs = new Set<string>();
  input.links.forEach((link, index) => {
    if (!link.from_project || !link.to_project) problems.push({ kind: "linkProjects", link: index });
    else {
      const pair = `${link.from_project}>${link.to_project}`;
      if (pairs.has(pair)) problems.push({ kind: "linkRepeated", link: index });
      pairs.add(pair);
    }
    if (link.ceiling === "full") problems.push({ kind: "linkCeiling", link: index });
    for (const field of ["read", "surface"] as const) {
      if (link[field].length > MAX_GLOBS) problems.push({ kind: "tooManyGlobs", link: index, field });
      for (const pattern of link[field]) {
        const error = validateGlob(pattern);
        if (error) problems.push({ kind: "glob", link: index, field, pattern, error });
      }
    }
  });
  return problems;
}

export function emptyLink(): BotLinkInput {
  return {
    from_project: "",
    to_project: "",
    role: "",
    read: [],
    surface: [],
    edit: "propose",
    ceiling: "edit",
    publish: "on_source_release",
    instructions: "",
  };
}

export function linkInputOf(link: BotLink): BotLinkInput {
  const { id, from_project, to_project, role, read, surface, edit, ceiling, publish, instructions } = link;
  return { id, from_project, to_project, role, read, surface, edit, ceiling, publish, instructions };
}

export function botInputOf(bot: Bot | null): BotInput {
  return {
    name: bot?.name ?? "",
    analyst_preset_id: bot?.analyst_preset_id ?? undefined,
    editor_preset_id: bot?.editor_preset_id ?? undefined,
    paused: bot?.paused ?? false,
    links: bot?.links.map(linkInputOf) ?? [],
  };
}

export const shortSha = (sha: string | null | undefined) => (sha ? sha.slice(0, 7) : "");

export const pullLabel = (pull: PullRef) => `${pull.owner}/${pull.repo}#${pull.number}`;

export const pullUrl = (pull: PullRef) => `https://github.com/${pull.owner}/${pull.repo}/pull/${pull.number}`;

/** `caminho:linhas @sha`, como o parecer cita. */
export function citationLabel(c: Pick<Citation, "path" | "start_line" | "end_line"> & { sha?: string | null }): string {
  const lines = c.end_line > c.start_line ? `${c.start_line}-${c.end_line}` : `${c.start_line}`;
  return c.sha ? `${c.path}:${lines} @${shortSha(c.sha)}` : `${c.path}:${lines}`;
}

/**
 * Reconhece o endereço de um PR do GitHub (`https://github.com/o/r/pull/42`, com ou sem esquema, com
 * `/files` no fim) ou `o/r#42`. Só para mostrar o que vai ser analisado: o daemon confere de novo.
 */
export function parsePullUrl(text: string): PullRef | null {
  const value = text.trim();
  const short = /^([\w.-]+)\/([\w.-]+)#(\d+)$/.exec(value);
  const long = /^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+)\/([\w.-]+)\/pull\/(\d+)(?:[/?#].*)?$/i.exec(value);
  const match = short ?? long;
  if (!match) return null;
  const number = Number(match[3]);
  if (!Number.isSafeInteger(number) || number <= 0 || number > 0xffffffff) return null;
  return { owner: match[1]!, repo: match[2]!, number };
}

/** Mesma regra de `GapState::is_pending`: ainda pede trabalho. */
export const isPendingGap = (state: GapState) =>
  state === "open" || state === "preparing" || state === "ready" || state === "published" || state === "stale" || state === "conflict";

/** "Preparar edição" vale para a lacuna aberta ou desatualizada, num vínculo que permite editar. */
export const canPrepare = (state: GapState, edit: BotLink["edit"]) => edit !== "off" && (state === "open" || state === "stale");

/** Toda lacuna pendente pode ser ignorada, também a publicada (o PR do destino fica como está no GitHub). */
export const canIgnore = (state: GapState) => isPendingGap(state);

export const canPublish = (state: GapState) => state === "ready";

export const isTerminalRequest = (state: RequestState) => state === "closed_unmerged";

/** Classe do token de cor de um veredito (ou do estado de um destino). */
export function verdictTone(verdict: Verdict | CoverageState): string {
  switch (verdict) {
    case "needs_update":
      return "text-failed";
    case "incomplete":
    case "unreachable":
    case "undetermined":
      return "text-cancelled";
    case "covered":
    case "no_impact":
      return "text-completed";
    case "consulted_silent":
      return "text-muted-fg";
  }
}

export function gapTone(state: GapState): string {
  switch (state) {
    case "open":
    case "conflict":
      return "text-failed";
    case "stale":
      return "text-cancelled";
    case "preparing":
      return "text-preparing";
    case "ready":
      return "text-review";
    case "published":
      return "text-running";
    case "done":
      return "text-completed";
    default:
      return "text-muted-fg";
  }
}

export function requestTone(state: RequestState): string {
  switch (state) {
    case "open":
      return "text-running";
    case "merged":
      return "text-review";
    case "released":
      return "text-completed";
    case "closed_unmerged":
      return "text-muted-fg";
  }
}

/** "Marcar como em produção" só faz sentido com o PR mesclado e sem release conhecida. */
export const canMarkReleased = (request: Pick<DocRequest, "state">) => request.state === "merged";

/**
 * A análise que o parecer mostra: a do commit atual do pedido (`head_sha`), a concluída e não superada ou, sem
 * ela, a mais nova desse commit (rodando, com falha). Uma análise de commit anterior não vale pelo atual: só
 * aparece quando o commit atual ainda não tem nenhuma (o parecer avisa que há commit novo). `analyses` vem da
 * mais nova para a mais antiga.
 */
export function currentAnalysis(analyses: readonly Analysis[], headSha: string | null | undefined): Analysis | undefined {
  const ofHead = headSha ? analyses.filter((a) => a.head_sha === headSha) : [];
  const pool = ofHead.length > 0 ? ofHead : analyses;
  return pool.find((a) => a.status === "done" && !a.superseded_by) ?? pool[0];
}

/**
 * Todos os `BotEventKind`: o `satisfies` faz o `tsc` cobrar aqui um tipo novo do daemon, e o teste dos idiomas
 * confere que cada um tem rótulo (`docbot.event.<kind>`) em inglês e em português.
 */
export const EVENT_KINDS = Object.keys({
  request_opened: true,
  analysis_started: true,
  analysis_done: true,
  analysis_failed: true,
  superseded: true,
  gap_opened: true,
  gap_changed: true,
  pull_merged: true,
  pull_closed: true,
  released: true,
  edit_prepared: true,
  published: true,
} satisfies Record<BotEventKind, true>) as BotEventKind[];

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
