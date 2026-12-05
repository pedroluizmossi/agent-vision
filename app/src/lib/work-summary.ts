import type { UIMessage } from "@tanstack/ai";

/**
 * O que um bloco de ferramentas fez, em palavras ("Rodou 2 comandos, editou 1 arquivo"), e o que um turno mudou
 * nos arquivos. Os nomes vêm das três CLIs (Claude Code, Codex, Oh My Pi); nome desconhecido conta como ferramenta.
 */

export type WorkKind = "command" | "edit" | "read" | "search" | "web" | "thinking" | "other";

const KINDS: Record<string, WorkKind> = {
  Bash: "command",
  BashOutput: "command",
  shell: "command",
  local_shell: "command",
  exec_command: "command",
  bash: "command",
  Edit: "edit",
  MultiEdit: "edit",
  Write: "edit",
  NotebookEdit: "edit",
  file_change: "edit",
  apply_patch: "edit",
  edit: "edit",
  write: "edit",
  Read: "read",
  NotebookRead: "read",
  read: "read",
  Glob: "search",
  Grep: "search",
  LS: "search",
  grep: "search",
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

/** Os caminhos que a entrada de uma ferramenta de arquivo cita (`file_path`, `path`, ou a lista do Codex). */
export function inputFiles(input: unknown): string[] {
  const one = (value: unknown): string[] => {
    if (!value || typeof value !== "object") return [];
    const record = value as Record<string, unknown>;
    for (const key of ["file_path", "path", "notebook_path"]) {
      if (typeof record[key] === "string" && record[key]) return [record[key] as string];
    }
    return Array.isArray(record.changes) ? record.changes.flatMap(one) : [];
  };
  return Array.isArray(input) ? input.flatMap(one) : one(input);
}

/** Um arquivo mudado no turno; `added`/`removed` só quando a entrada da ferramenta permite contar. */
export type FileChange = { path: string; added: number | null; removed: number | null };

const lines = (text: unknown) => (typeof text === "string" && text !== "" ? text.split("\n").length : 0);

/**
 * O que as chamadas de edição bem-sucedidas mudaram, por arquivo. As linhas são contadas pela entrada (o trecho
 * trocado no `Edit`, o conteúdo inteiro no `Write`): é uma estimativa, não o diff do git.
 */
export function fileChanges(calls: { name: string; input: unknown; failed: boolean }[]): FileChange[] {
  const byPath = new Map<string, FileChange>();
  for (const call of calls) {
    if (call.failed || workKind(call.name) !== "edit") continue;
    const input = (call.input ?? {}) as Record<string, unknown>;
    const counted: [number, number] | null =
      call.name === "Edit" ? [lines(input.new_string), lines(input.old_string)]
      : call.name === "MultiEdit" && Array.isArray(input.edits)
        ? (input.edits as Record<string, unknown>[]).reduce<[number, number]>(
          (sum, edit) => [sum[0] + lines(edit.new_string), sum[1] + lines(edit.old_string)], [0, 0])
      : call.name === "Write" ? [lines(input.content), 0]
      : null;
    for (const path of inputFiles(call.input)) {
      const before = byPath.get(path);
      const merge = (a: number | null | undefined, b: number | null) => (a === null || b === null ? null : (a ?? 0) + b);
      byPath.set(path, {
        path,
        added: merge(before?.added, counted?.[0] ?? null),
        removed: merge(before?.removed, counted?.[1] ?? null),
      });
    }
  }
  return [...byPath.values()];
}

/** O que a conversa inteira mudou nos arquivos: as edições de todos os turnos, sem as que falharam. */
export function conversationChanges(messages: ReadonlyArray<UIMessage>): FileChange[] {
  const failed = new Set<string>();
  for (const message of messages) {
    for (const part of message.parts) if (part.type === "tool-result" && part.state === "error") failed.add(part.toolCallId);
  }
  return fileChanges(messages.flatMap((message) => message.parts.flatMap((part) =>
    part.type === "tool-call" ? [{ name: part.name, input: part.input, failed: failed.has(part.id) }] : [])));
}
