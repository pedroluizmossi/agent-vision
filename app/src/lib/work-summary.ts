import type { UIMessage } from "@tanstack/ai";
import type { ContentSize, ToolPatch } from "@/bindings/core";
import { editDiff } from "./line-diff";
import { isWindowsPath, pathDepth, relativeTo, trimPath } from "./paths";

/**
 * O que um bloco de ferramentas fez, em palavras ("Rodou 2 comandos, editou 1 arquivo"), e o que um turno mudou
 * nos arquivos. Os nomes vêm das CLIs (Claude Code, Codex, Oh My Pi, Antigravity); nome desconhecido conta como ferramenta.
 */

export type WorkKind = "command" | "edit" | "read" | "search" | "web" | "thinking" | "other";

const KINDS: Record<string, WorkKind> = {
  Bash: "command",
  BashOutput: "command",
  shell: "command",
  local_shell: "command",
  exec_command: "command",
  bash: "command",
  PowerShell: "command",
  run_command: "command",
  Edit: "edit",
  MultiEdit: "edit",
  Write: "edit",
  NotebookEdit: "edit",
  file_change: "edit",
  apply_patch: "edit",
  edit: "edit",
  write: "edit",
  write_file: "edit",
  Read: "read",
  NotebookRead: "read",
  read: "read",
  read_file: "read",
  Glob: "search",
  Grep: "search",
  LS: "search",
  grep: "search",
  glob: "search",
  find: "search",
  ls: "search",
  WebFetch: "web",
  WebSearch: "web",
  web_search: "web",
  fetch: "web",
};

export function workKind(name: string): WorkKind {
  return KINDS[name] ?? "other";
}

/** Uma chamada do bloco: o tipo e, quando a entrada diz, os arquivos que ela tocou. */
export type WorkCall = { kind: WorkKind; files?: string[] };

/** Quantas de cada tipo, na ordem em que aparecem; edição e leitura contam arquivos diferentes quando dá. */
export function workCounts(calls: WorkCall[]): { kind: WorkKind; count: number }[] {
  const order: WorkKind[] = [];
  const perKind = new Map<WorkKind, number>();
  const files = new Map<WorkKind, Set<string>>();
  for (const call of calls) {
    if (!perKind.has(call.kind)) order.push(call.kind);
    perKind.set(call.kind, (perKind.get(call.kind) ?? 0) + 1);
    if (call.files?.length) {
      const set = files.get(call.kind) ?? new Set<string>();
      for (const file of call.files) set.add(file);
      files.set(call.kind, set);
    }
  }
  return order.map((kind) => {
    const byFile = (kind === "edit" || kind === "read") && calls.every((c) => c.kind !== kind || c.files?.length);
    return { kind, count: byFile ? files.get(kind)!.size : perKind.get(kind)! };
  });
}

/**
 * Os arquivos de um patch em texto: o do `edit` do Oh My Pi (`[caminho#TAG]`, com `MV` para o nome novo) ou o do `apply_patch`
 * do Codex (`*** Update File:`, com `*** Move to:`). As linhas de conteúdo começam com `+`, `-` ou espaço e não se confundem
 * com os cabeçalhos.
 */
function patchFiles(patch: string): string[] {
  const apply = patch.trimStart().startsWith("*** Begin Patch");
  const files: string[] = [];
  for (const line of patch.split("\n")) {
    const header = /^\[(.+)#[0-9A-Fa-f]{4}\]\s*$/.exec(line)
      ?? (apply ? /^\*\*\* (?:Add|Update|Delete) File: (.+?)\s*$/.exec(line) : null);
    if (header) files.push(header[1]!);
    const moved = /^(?:MV|\*\*\* Move to:)\s+(.+?)\s*$/.exec(line);
    if (moved && files.length) files[files.length - 1] = moved[1]!.replace(/^"(.*)"$/, "$1");
  }
  return files;
}

/** Os caminhos que a entrada de uma ferramenta de arquivo cita (`file_path`, `path`, o `Path` do Antigravity ou a lista do Codex). */
export function inputFiles(input: unknown): string[] {
  const one = (value: unknown): string[] => {
    if (!value || typeof value !== "object") return [];
    const record = value as Record<string, unknown>;
    for (const key of ["file_path", "path", "Path", "notebook_path"]) {
      if (typeof record[key] === "string" && record[key]) return [record[key] as string];
    }
    if (Array.isArray(record.changes)) return record.changes.flatMap(one);
    return typeof record.input === "string" ? patchFiles(record.input) : [];
  };
  // A sessão local do Codex guarda o `apply_patch` como o texto do patch, sem um objeto em volta.
  if (typeof input === "string") return patchFiles(input);
  return Array.isArray(input) ? input.flatMap(one) : one(input);
}

/** Um arquivo mudado no turno, com contagem parcial se só algumas edições têm linhas registradas. */
export type FileChange = { path: string; added: number | null; removed: number | null; partial?: boolean };

/** Mudanças do Codex com as contagens que o daemon recuperou do histórico. */
export function codexFileChanges(input: unknown): (FileChange & { change: string })[] {
  if (!Array.isArray(input)) return [];
  const countOf = (value: unknown) => typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
  return input.flatMap((item) => {
    if (typeof item?.path !== "string" || !item.path) return [];
    return [{
      path: item.path,
      change: typeof item.kind === "string" ? item.kind : "update",
      added: countOf(item.added),
      removed: countOf(item.removed),
    }];
  });
}

export function sumFileChangeLines(changes: FileChange[]) {
  const counted = changes.filter((change) => change.added != null && change.removed != null);
  return {
    added: counted.length ? counted.reduce((sum, change) => sum + (change.added ?? 0), 0) : null,
    removed: counted.length ? counted.reduce((sum, change) => sum + (change.removed ?? 0), 0) : null,
    partial: counted.length < changes.length || counted.some((change) => change.partial),
  };
}

/** Como o git conta: a quebra no fim do arquivo não abre outra linha. */
const lines = (text: unknown) => (typeof text === "string" && text !== "" ? text.replace(/\n$/, "").split("\n").length : 0);

/**
 * O que as chamadas de edição bem-sucedidas mudaram, por arquivo. As linhas são contadas pela entrada (o diff do
 * trecho trocado no `Edit`, o conteúdo inteiro no `Write` de um arquivo novo, ou o tamanho que ele tinha antes de a retenção o encurtar, `full`)
 * ou pelo diff que a CLI mandou (`patch`): é uma estimativa, não o diff do git.
 */
export function fileChanges(calls: EditCall[]): FileChange[] {
  const byPath = new Map<string, FileChange>();
  for (const call of calls) {
    if (call.failed || workKind(call.name) !== "edit") continue;
    const input = (call.input ?? {}) as Record<string, unknown>;
    // O patch em texto não diz o trecho trocado: as linhas ficam sem contagem.
    const edits = call.name === "Edit" || call.name === "edit" && typeof input.input !== "string" ? [input]
      : call.name === "MultiEdit" && Array.isArray(input.edits)
        ? input.edits.filter((edit): edit is Record<string, unknown> => edit != null && typeof edit === "object")
      : null;
    const counted: [number, number] | null =
      call.patch ? [call.patch.added, call.patch.removed]
      : edits ? edits.map(editDiff).reduce<[number, number]>((sum, diff) => [sum[0] + diff.added, sum[1] + diff.removed], [0, 0])
      : call.name === "Write" || call.name === "write" ? [call.full?.lines ?? lines(input.content), 0]
      : null;
    const files = call.name === "file_change" ? codexFileChanges(call.input)
      : inputFiles(call.input).map((path) => ({ path, added: counted?.[0] ?? null, removed: counted?.[1] ?? null }));
    for (const { path, added, removed } of files) {
      const before = byPath.get(path);
      const merge = (a: number | null | undefined, b: number | null) => a == null && b == null ? null : (a ?? 0) + (b ?? 0);
      const partial = before && (before.partial || before.added == null || before.removed == null || added == null || removed == null);
      byPath.set(path, {
        path,
        added: merge(before?.added, added),
        removed: merge(before?.removed, removed),
        ...(partial && (before.added != null || added != null) && { partial: true }),
      });
    }
  }
  return [...byPath.values()];
}

/**
 * Como mostrar o caminho de um arquivo mudado: relativo à pasta conhecida mais funda que o contém (a worktree, o
 * repositório, a pasta da tarefa ou da sessão), com `/`. O caminho já relativo que a CLI mandou fica como veio
 * (sem `./`); o que cai fora de todas as pastas fica inteiro, para não parecer ser do projeto.
 */
export function changePath(path: string, roots: ReadonlyArray<string | null | undefined>): string {
  if (!path.startsWith("/") && !isWindowsPath(path)) return path.replace(/^\.[\\/]/, "");
  const root = roots
    .filter((dir): dir is string => !!dir && relativeTo(path, dir) != null)
    .sort((a, b) => pathDepth(b) - pathDepth(a))[0];
  const relative = root == null ? null : relativeTo(path, root);
  return relative ? relative : trimPath(path);
}

export type EditCall = { name: string; input: unknown; failed: boolean; patch?: ToolPatch; full?: ContentSize };

function conversationCalls(messages: ReadonlyArray<UIMessage>): EditCall[] {
  const failed = new Set<string>();
  for (const message of messages) {
    for (const part of message.parts) if (part.type === "tool-result" && part.state === "error") failed.add(part.toolCallId);
  }
  return messages.flatMap((message) => {
    const { patches, fullContent } = (message as { metadata?: { patches?: Record<string, ToolPatch>; fullContent?: Record<string, ContentSize> } }).metadata ?? {};
    return message.parts.flatMap((part) =>
      part.type === "tool-call" ? [{ name: part.name, input: part.input, failed: failed.has(part.id), patch: patches?.[part.id], full: fullContent?.[part.id] }] : []);
  });
}

/** O que a conversa inteira mudou nos arquivos: as edições de todos os turnos, sem as que falharam. */
export function conversationChanges(messages: ReadonlyArray<UIMessage>): FileChange[] {
  return fileChanges(conversationCalls(messages));
}

/** Um arquivo que a conversa editou, com o texto de cada edição, na ordem. Sem trecho registrado, `patch` é vazio. */
export type EditedFile = FileChange & { patch: string };

/**
 * As edições da conversa por arquivo, com o diff do que o agent mandou às ferramentas. Vale em qualquer pasta e mesmo depois de um
 * commit, porque não depende do git; o que um comando mudou (`sed`, script) não aparece. O arquivo que a retenção encurtou acaba
 * em `…`.
 */
export function conversationEdits(messages: ReadonlyArray<UIMessage>): EditedFile[] {
  const calls = conversationCalls(messages);
  const patches = new Map<string, string[]>();
  for (const { name, input, failed, patch, full } of calls) {
    if (failed || workKind(name) !== "edit") continue;
    const files = inputFiles(input);
    const record = (input ?? {}) as Record<string, unknown>;
    const texts = patch ? [patch.diff]
      : (name === "Write" || name === "write") && typeof record.content === "string"
        ? [record.content.replace(/\n$/, "").split("\n").map((line) => `+${line}`).join("\n") + (full ? "\n …" : "")]
      : (Array.isArray(record.edits) ? record.edits : [record])
        .filter((edit): edit is Record<string, unknown> => edit != null && typeof edit === "object")
        .map((edit) => editDiff(edit).lines.join("\n"));
    // Um diff de vários arquivos numa chamada só não diz de quem é cada linha.
    if (files.length !== 1) continue;
    const found = texts.filter(Boolean);
    if (found.length) patches.set(files[0]!, [...(patches.get(files[0]!) ?? []), ...found]);
  }
  return fileChanges(calls).map((change) => ({ ...change, patch: (patches.get(change.path) ?? []).map((text) => `@@ @@\n${text}`).join("\n") }));
}
