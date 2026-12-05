import type { PermissionBy, PermissionSuggestion, ToolRule } from "@/api";
import { toolSummary } from "@/lib/format";

/** Linhas de conteúdo que o cartão de um pedido mostra de uma escrita ou edição; o resto fica de fora. */
export const PREVIEW_LINES = 40;

/** O que um pedido de permissão quer fazer, em forma de ler (ADR 0028). */
export type PermissionPreview =
  | { kind: "command"; command: string; description?: string }
  | { kind: "write"; path: string; content: string; lines: number; cut: boolean }
  | { kind: "edit"; path: string; diff: string; edits: number; cut: boolean }
  | { kind: "other"; summary: string; json: string };

const SHELL_TOOLS = new Set(["Bash", "shell", "PowerShell"]);

const text = (value: unknown) => (typeof value === "string" ? value : undefined);

/** As primeiras `PREVIEW_LINES` linhas e se ficou alguma de fora. */
function firstLines(lines: string[]): { text: string; cut: boolean } {
  return { text: lines.slice(0, PREVIEW_LINES).join("\n"), cut: lines.length > PREVIEW_LINES };
}

const diffLines = (before: string, after: string) => [
  ...(before ? before.split("\n").map((line) => `-${line}`) : []),
  ...(after ? after.split("\n").map((line) => `+${line}`) : []),
];

/**
 * Lê a entrada da ferramenta: o comando de um Bash, o arquivo e o começo do conteúdo de um Write, as trocas de
 * um Edit; o resto vai como JSON. A entrada vem do modelo: nada aqui confia na forma dela.
 */
export function permissionPreview(tool: string, input: unknown): PermissionPreview {
  const obj = input != null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>) : null;
  if (obj && SHELL_TOOLS.has(tool)) {
    const command = text(obj.command) ?? toolSummary(input);
    const description = text(obj.description);
    return { kind: "command", command, ...(description ? { description } : {}) };
  }
  const path = obj ? text(obj.file_path) ?? text(obj.notebook_path) ?? text(obj.path) : undefined;
  if (obj && path && tool === "Write" && typeof obj.content === "string") {
    const lines = obj.content.split("\n");
    const { text: content, cut } = firstLines(lines);
    return { kind: "write", path, content, lines: lines.length, cut };
  }
  if (obj && path && (tool === "Edit" || tool === "MultiEdit")) {
    const edits = tool === "Edit"
      ? [obj]
      : Array.isArray(obj.edits) ? obj.edits.filter((e): e is Record<string, unknown> => e != null && typeof e === "object") : [];
    if (edits.length > 0) {
      const lines = edits.flatMap((edit, i) => [
        ...(i > 0 ? ["…"] : []),
        ...diffLines(text(edit.old_string) ?? "", text(edit.new_string) ?? ""),
      ]);
      const { text: diff, cut } = firstLines(lines);
      return { kind: "edit", path, diff, edits: edits.length, cut };
    }
  }
  // O resumo só ajuda quando acha um campo conhecido (caminho, URL, busca); senão repetiria o JSON.
  const summary = input == null ? "" : toolSummary(input);
  return { kind: "other", summary: summary === JSON.stringify(input) ? "" : summary, json: JSON.stringify(input ?? null, null, 2) };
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
