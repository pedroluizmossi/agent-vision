import type { Bot, ContextRef } from "@/api";
import { matchScore, rankFiles } from "@/lib/file-match";
import { textMatcher } from "@/lib/text-search";

export type ContextOption = { ref: ContextRef; label: string; chat?: boolean };
type Scope = { files: string[]; folders: string[]; bots?: Bot[]; options?: ContextOption[] };
type Choice = { kind: "bot"; bot: Bot } | { kind: "path"; path: string } | { kind: "context"; option: ContextOption };

type Source = {
  id: string;
  label: string;
  search: (scope: Scope, query: string) => Choice[];
};

export function contextKey(ref: ContextRef) {
  if (ref.kind === "project_file") return JSON.stringify([ref.kind, ref.projectId, ref.path]);
  return ref.kind === "task" ? ref.id : ref.kind;
}

function reference(path: string): Choice {
  return { kind: "path", path };
}

function contextSource(id: string, accepts: (option: ContextOption) => boolean): Source {
  return {
    id,
    label: "context." + id,
    search: ({ options }) => (options ?? []).filter(accepts).map(option => ({ kind: "context", option })),
  };
}

const sources: Source[] = [
  {
    id: "bots",
    label: "bots.mention.bots",
    search({ bots }, query) {
      const matches = textMatcher(query);
      return (bots ?? []).filter(bot => matches(bot.name)).map(bot => ({ kind: "bot", bot }));
    },
  },
  {
    id: "files",
    label: "bots.mention.files",
    search: ({ files, options }, query) => rankFiles(files, query, options && !query.trim() ? 4 : 50).map(reference),
  },
  contextSource("projectFiles", option => option.ref.kind === "project_file"),
  contextSource("git", option => option.ref.kind === "git"),
  {
    id: "folders",
    label: "delegate.folders",
    search: ({ folders }, query) => rankFiles(folders, query, query.trim() ? 5 : 3).map(reference),
  },
  contextSource("tasks", option => option.ref.kind === "task" && !option.chat),
  contextSource("chats", option => !!option.chat),
];

function key(choice: Choice) {
  switch (choice.kind) {
    case "bot": return choice.bot.id;
    case "path": return choice.path;
    case "context": return contextKey(choice.option.ref);
  }
}

export function contextGroups(scope: Scope, query: string) {
  const q = query.trim().toLowerCase();
  const matches = textMatcher(query);
  const groups = sources.map(({ id, label, search }) => ({
    id,
    label,
    items: search(scope, query).map(choice => ({ value: id + ":" + key(choice), choice })),
  })).filter(group => group.items.length > 0);

  // Enter escolhe a primeira opção. Em empate, a ordem é a do registro.
  function priority({ items }: (typeof groups)[number]) {
    const first = items[0].choice;
    if (first.kind === "bot") return Number.MAX_VALUE;
    if (first.kind === "context") return q && matches(first.option.label) ? 300 : 0;
    return q ? matchScore(first.path, q) ?? 0 : 0;
  }
  return groups.sort((a, b) => priority(b) - priority(a));
}
