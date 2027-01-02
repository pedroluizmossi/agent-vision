import type { Bot, ContextRef } from "@/api";
import { matchScore, rankFiles } from "@/lib/file-match";
import { textMatcher } from "@/lib/text-search";

/** `detail`: o texto apagado ao lado. `source`: o plugin de onde veio o item, que dá nome ao grupo. */
export type ContextOption = { ref: ContextRef; label: string; chat?: boolean; detail?: string; source?: string };
type Scope = { files: string[]; folders: string[]; bots?: Bot[]; options?: ContextOption[] };
type Choice = { kind: "bot"; bot: Bot } | { kind: "path"; path: string } | { kind: "context"; option: ContextOption };

type Source = {
  id: string;
  label: string;
  /** O nome já pronto, no lugar da chave de `label`. */
  name?: string;
  search: (scope: Scope, query: string) => Choice[];
};

export function contextKey(ref: ContextRef) {
  if (ref.kind === "project_file") return JSON.stringify([ref.kind, ref.projectId, ref.path]);
  if (ref.kind === "work_item" || ref.kind === "plugin_item") return JSON.stringify([ref.kind, ref.provider, ref.id]);
  if (ref.kind === "pull") return "pull:" + ref.number;
  return ref.kind === "task" ? ref.id : ref.kind;
}

const MAX_FILES_WITH_REMOTE = 5;
const remote = ({ ref }: ContextOption) => ref.kind === "work_item" || ref.kind === "pull" || ref.kind === "plugin_item";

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
    // Numa busca, muitos arquivos empurrariam para fora da vista o que os serviços acharam.
    search: ({ files, options }, query) => rankFiles(files, query, options && !query.trim() ? 4 : options?.some(remote) ? MAX_FILES_WITH_REMOTE : 50).map(reference),
  },
  contextSource("projectFiles", option => option.ref.kind === "project_file"),
  contextSource("git", option => option.ref.kind === "git"),
  contextSource("workItems", option => option.ref.kind === "work_item"),
  contextSource("pulls", option => option.ref.kind === "pull"),
  {
    id: "folders",
    label: "delegate.folders",
    search: ({ folders }, query) => rankFiles(folders, query, query.trim() ? 5 : 3).map(reference),
  },
  contextSource("tasks", option => option.ref.kind === "task" && !option.chat),
  contextSource("chats", option => !!option.chat),
];

/** Um grupo por plugin, com o nome dele. */
function pluginSources(options: readonly ContextOption[]): Source[] {
  const names = new Map<string, string>();
  for (const { ref, source } of options) if (ref.kind === "plugin_item") names.set(ref.provider, source ?? ref.provider);
  return [...names].map(([provider, name]) => ({
    ...contextSource("plugin." + provider, option => option.ref.kind === "plugin_item" && option.ref.provider === provider), name,
  }));
}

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
  const groups = [...sources, ...pluginSources(scope.options ?? [])].map(({ id, label, name, search }) => ({
    id,
    label,
    name,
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
