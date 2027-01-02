// "Pedir ao agent" no editor: monta o prompt do Delegar a partir de um trecho de arquivo.
// Lógica pura; os textos traduzidos chegam prontos em `labels`.
import type { Autonomy } from "@/api";
import type { MessagePart } from "@/bindings/core";
import { joinPath, relativeTo, samePath } from "@/lib/paths";

/** Acima disso o trecho é cortado e o prompt avisa quantas linhas ficaram de fora. */
export const ASK_MAX_LINES = 200;

/** Trecho do editor: linhas inteiras de `start` a `end` (1 em diante). */
export interface Snippet {
  start: number;
  end: number;
  text: string;
}

export interface AskLabels {
  /** Cabeçalho com a referência já formatada (`caminho:L10-L20`). */
  header: (reference: string) => string;
  /** Aviso de corte: quantas linhas foram mostradas de quantas. */
  truncated: (shown: number, total: number) => string;
}

/** Payload de `runAction("tasks.delegate")` que só preenche o prompt e o projeto (e, se vier, a autonomia). */
export interface DelegatePrefill {
  kind: "prefill";
  onSubmitted?: (taskId: string) => void;
  prompt: string;
  /** O que foi com o pedido de onde este saiu. */
  parts?: MessagePart[];
  /** Pasta da tarefa ou do projeto; o Delegar escolhe o projeto que a contém. Vazia: mantém o projeto. */
  cwd: string;
  /** Nome de um preset (ou função livre) para o campo "Preset ou função". */
  role?: string;
  /** Autonomia deste pedido (os pedidos prontos do assistente de configuração vão só leitura). */
  autonomy?: Autonomy;
}

export const isPrefill = (value: unknown): value is DelegatePrefill =>
  typeof value === "object" && value !== null
  && (value as DelegatePrefill).kind === "prefill"
  && typeof (value as DelegatePrefill).prompt === "string"
  && typeof (value as DelegatePrefill).cwd === "string";

// Extensão → rótulo de linguagem do bloco de código (o que os renderizadores de markdown entendem).
const FENCE: Record<string, string> = {
  ts: "ts", tsx: "tsx", mts: "ts", cts: "ts", js: "js", jsx: "jsx", mjs: "js", cjs: "js",
  rs: "rust", py: "python", rb: "ruby", go: "go", java: "java", kt: "kotlin", kts: "kotlin",
  swift: "swift", c: "c", h: "c", cc: "cpp", cpp: "cpp", hpp: "cpp", cs: "csharp", php: "php",
  sh: "sh", bash: "bash", zsh: "zsh", fish: "fish", ps1: "powershell",
  json: "json", jsonc: "jsonc", yaml: "yaml", yml: "yaml", toml: "toml", xml: "xml", ini: "ini",
  html: "html", htm: "html", css: "css", scss: "scss", less: "less", vue: "vue", svelte: "svelte",
  md: "markdown", mdx: "mdx", sql: "sql", graphql: "graphql", gql: "graphql", lua: "lua",
  dart: "dart", scala: "scala", ex: "elixir", exs: "elixir", hs: "haskell", zig: "zig", nix: "nix",
};
const FENCE_NAMES: Record<string, string> = {
  dockerfile: "dockerfile", makefile: "makefile", "cmakelists.txt": "cmake",
};

/** Linguagem do bloco de código pelo nome do arquivo; vazio quando não reconhece. */
export function fenceLanguage(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  if (FENCE_NAMES[name]) return FENCE_NAMES[name];
  const dot = name.lastIndexOf(".");
  return dot > 0 ? FENCE[name.slice(dot + 1)] ?? "" : "";
}

/** `caminho:L10-L20`, ou `caminho:L10` numa linha só. */
export function lineReference(path: string, start: number, end: number): string {
  return start === end ? `${path}:L${start}` : `${path}:L${start}-L${end}`;
}

/**
 * Caminho relativo à pasta do projeto. `base` é a pasta de onde o caminho parte: o `cwd` da tarefa
 * ou, com worktree, o repositório original (os arquivos de uma worktree são relativos à raiz
 * dela). Fora do projeto, fica o caminho absoluto. `path` vem com `/`; as pastas seguem a regra de
 * `lib/paths.ts` (também no Windows).
 */
export function projectRelative(path: string, base: string, projectPath: string | undefined): string {
  if (!projectPath || samePath(base, projectPath)) return path;
  const absolute = joinPath(base, path);
  return relativeTo(absolute, projectPath) ?? absolute;
}

/**
 * Prompt com o cabeçalho, o trecho num bloco de código e uma linha vazia no fim para o pedido.
 * Trechos acima de `ASK_MAX_LINES` linhas são cortados, com aviso.
 */
export function askPrompt(path: string, snippet: Snippet | null, labels: AskLabels): string {
  if (!snippet) return `${labels.header(path)}\n\n`;
  const lines = snippet.text.replace(/\r?\n$/, "").split(/\r?\n/);
  const total = lines.length;
  const shown = lines.slice(0, ASK_MAX_LINES);
  // A cerca precisa ser mais longa que qualquer sequência de crases dentro do trecho.
  const longest = Math.max(0, ...(snippet.text.match(/`+/g) ?? []).map((run) => run.length));
  const fence = "`".repeat(Math.max(3, longest + 1));
  const parts = [
    labels.header(lineReference(path, snippet.start, snippet.end)),
    "",
    `${fence}${fenceLanguage(path)}`,
    ...shown,
    fence,
  ];
  if (total > ASK_MAX_LINES) parts.push(labels.truncated(ASK_MAX_LINES, total));
  return `${parts.join("\n")}\n\n`;
}
