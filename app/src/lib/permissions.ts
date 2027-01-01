import type { PermissionBy, PermissionSuggestion, ToolRule } from "@/api";
import type { ContentSize, ToolPatch } from "@/bindings/core";
import { toolSummary } from "@/lib/format";
import { editDiff } from "@/lib/line-diff";
import { codexFileChanges, inputFiles } from "@/lib/work-summary";

/** Linhas de conteúdo que o cartão de um pedido mostra de uma escrita ou edição; o resto fica de fora. */
export const PREVIEW_LINES = 40;

/** O que um pedido de permissão quer fazer, em forma de ler (ADR 0028). */
export type PermissionPreview =
  | { kind: "command"; command: string; description?: string }
  // `stored`: as linhas que o arquivo tinha, quando a retenção deixou só o começo dele na conversa.
  | { kind: "write"; path: string; content: string; lines: number; cut: boolean; stored?: number }
  | { kind: "edit"; path: string; diff: string; edits: number; added: number; removed: number; cut: boolean; stored?: number }
  | { kind: "files"; files: ReturnType<typeof codexFileChanges> }
  | { kind: "other"; summary: string; json: string };

/** Linhas de um diff ou arquivo novo que a conversa mostra de uma edição; o resto fica de fora. */
export const TRANSCRIPT_LINES = 400;

/** As ferramentas de edição das CLIs: as do Claude Code e as do Oh My Pi (`edit`/`write`, em minúsculas). */
const EDIT_TOOLS = new Set(["Edit", "MultiEdit", "edit"]);
const WRITE_TOOLS = new Set(["Write", "write"]);

const EXTENSION_LANGUAGE: Record<string, string> = {
  css: "css", html: "html", js: "javascript", jsx: "jsx", json: "json", md: "markdown", py: "python", sh: "bash",
  sql: "sql", ts: "typescript", tsx: "tsx", yaml: "yaml", yml: "yaml", rs: "rust", go: "go", java: "java",
  toml: "toml", cs: "csharp",
};

/** A linguagem do realce pela extensão do arquivo; sem ela, texto. */
export const languageOf = (path: string) => EXTENSION_LANGUAGE[path.split(".").pop()?.toLowerCase() ?? ""] ?? "text";

const SHELL_TOOLS = new Set(["Bash", "shell", "PowerShell"]);

/** A ferramenta roda um comando no shell, em qualquer CLI. */
export const runsCommand = (tool: string) => SHELL_TOOLS.has(tool) || tool === "bash" || tool === "exec_command" || tool === "run_command";

const text = (value: unknown) => (typeof value === "string" ? value : undefined);

/** As primeiras `limit` linhas e se ficou alguma de fora. */
function firstLines(lines: string[], limit: number): { text: string; cut: boolean } {
  return { text: lines.slice(0, limit).join("\n"), cut: lines.length > limit };
}

/**
 * Lê a entrada da ferramenta: o comando de um Bash, o arquivo e o começo do conteúdo de um Write, as trocas de
 * um Edit; o resto vai como JSON. A entrada vem do modelo: nada aqui confia na forma dela.
 */
export function permissionPreview(tool: string, input: unknown, limit = PREVIEW_LINES): PermissionPreview {
  const obj = input != null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>) : null;
  if (obj && SHELL_TOOLS.has(tool)) {
    const command = text(obj.command) ?? toolSummary(input);
    const description = text(obj.description);
    return { kind: "command", command, ...(description ? { description } : {}) };
  }
  const path = obj ? text(obj.file_path) ?? text(obj.notebook_path) ?? text(obj.path) : undefined;
  if (obj && path && WRITE_TOOLS.has(tool) && typeof obj.content === "string") {
    const lines = obj.content.replace(/\n$/, "").split("\n");
    const { text: content, cut } = firstLines(lines, limit);
    return { kind: "write", path, content, lines: lines.length, cut };
  }
  if (obj && path && EDIT_TOOLS.has(tool)) {
    const edits = tool === "MultiEdit"
      ? Array.isArray(obj.edits) ? obj.edits.filter((e): e is Record<string, unknown> => e != null && typeof e === "object") : []
      : [obj];
    if (edits.length > 0) {
      const diffs = edits.map(editDiff);
      const lines = diffs.flatMap((diff, i) => [...(i > 0 ? ["…"] : []), ...diff.lines]);
      const { text: diff, cut } = firstLines(lines, limit);
      const removed = diffs.reduce((sum, diff) => sum + diff.removed, 0);
      const added = diffs.reduce((sum, diff) => sum + diff.added, 0);
      return { kind: "edit", path, diff, edits: edits.length, added, removed, cut };
    }
  }
  if (tool === "file_change") {
    const files = codexFileChanges(input);
    if (files.length > 0) return { kind: "files", files };
  }
  // O resumo só ajuda quando acha um campo conhecido (caminho, URL, busca); senão repetiria o JSON.
  const summary = input == null ? "" : toolSummary(input);
  return { kind: "other", summary: summary === JSON.stringify(input) ? "" : summary, json: JSON.stringify(input ?? null, null, 2) };
}

/**
 * A edição como a conversa a mostra: a escrita sobre um arquivo que já existia e o `edit` do Oh My Pi (a entrada é um
 * patch próprio, sem o trecho antigo) aparecem pelo diff que a CLI mandou. `full`: o tamanho do arquivo que a retenção
 * encurtou na conversa.
 */
export function toolPreview(tool: string, input: unknown, patch?: ToolPatch, full?: ContentSize): PermissionPreview {
  const preview = permissionPreview(tool, input, TRANSCRIPT_LINES);
  if (!patch) return full && preview.kind === "write" ? { ...preview, lines: full.lines, cut: true, stored: full.lines } : preview;
  // Um diff de vários arquivos numa chamada só não diz de quem é cada linha.
  const files = preview.kind === "write" ? [preview.path] : tool === "edit" ? inputFiles(input) : [];
  if (files.length !== 1) return preview;
  const { text: diff, cut } = firstLines(patch.diff.split("\n"), TRANSCRIPT_LINES);
  return { kind: "edit", path: files[0]!, diff, edits: 1, added: patch.added, removed: patch.removed, cut, ...(full && { stored: full.lines }) };
}

/** Uma regra como o usuário a reconhece: o comando de um Bash (`npm test …` para o prefixo `npm test:*`). */
export function ruleText(rule: ToolRule): string {
  if (!rule.content) return rule.tool;
  if (SHELL_TOOLS.has(rule.tool)) return rule.content.replace(/:\*$/, " …");
  return `${rule.tool}(${rule.content})`;
}

/** O texto de uma sugestão, como chave do i18n e valores; `null` para a que o app não oferece. */
export type SuggestionLabel = { key: string; values: Record<string, unknown> };

/**
 * Como oferecer uma sugestão na voz do usuário: tudo vale só nesta sessão do processo. Regras que negam ou que
 * mandam perguntar não viram botão: a resposta que leva uma sugestão é sempre uma permissão.
 */
export function suggestionLabel(suggestion: PermissionSuggestion): SuggestionLabel | null {
  switch (suggestion.type) {
    case "add_rules":
      if (suggestion.behavior !== "allow" || suggestion.rules.length === 0) return null;
      return { key: "permission.suggest.rules", values: { rules: suggestion.rules.map(ruleText).join(", ") } };
    case "set_mode":
      return { key: `permission.suggest.mode.${suggestion.mode}`, values: {} };
    case "add_directories":
      if (suggestion.directories.length === 0) return null;
      return {
        key: "permission.suggest.directories",
        values: { count: suggestion.directories.length, directories: suggestion.directories.join(", ") },
      };
  }
}

/** As sugestões que viram botão, com o índice original (é ele que a resposta manda). */
export function offeredSuggestions(suggestions: ReadonlyArray<PermissionSuggestion> | undefined) {
  return (suggestions ?? []).flatMap((suggestion, index) => {
    const label = suggestionLabel(suggestion);
    return label ? [{ index, label }] : [];
  });
}

/** A chave do texto da decisão: quem decidiu e o que ficou. */
export function decisionKey(decision: { allow: boolean; by: PermissionBy }): string {
  if (decision.by === "user") return decision.allow ? "permission.decision.allowed" : "permission.decision.denied";
  return `permission.decision.${decision.by}`;
}
