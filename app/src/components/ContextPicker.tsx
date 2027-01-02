import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Command, CommandEmpty, CommandGroup, CommandGroupLabel, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { AtSignIcon, FileIcon, FolderIcon } from "lucide-react";
import type { Bot } from "@/api";
import { useContextSources } from "@/hooks/use-context-sources";
import type { ContextOption } from "@/lib/context/registry";
import { useProjects, useProjectFileIndex } from "@/lib/daemon";
import { useWorkspaces } from "@/lib/workspaces";
import { rankFiles } from "@/lib/file-match";
import { textMatcher } from "@/lib/text-search";
import { contextGroups } from "@/lib/context/registry";
import { Button } from "@ui-sdk/react/button";
import { contextIcon } from "./ContextChips";
import { EntityAvatar } from "./EntityAvatar";

export function ContextPicker({
  projectId,
  iconOnly = false,
  className = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none",
  open,
  onOpenChange,
  onPick,
  bots,
  onPickBot,
  conversation,
  anchor,
  finalFocus,
}: {
  projectId: string | undefined;
  /** Só o ícone `@` (a caixa de mensagem); o rótulo continua para leitores de tela. */
  iconOnly?: boolean;
  className?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (path: string) => void;
  bots?: Bot[];
  conversation?: { taskId?: string; add: (option: ContextOption) => void };
  onPickBot?: (bot: Bot) => void;
  /** Onde o menu abre quando quem o chama já tem o botão (o `+` da conversa): sem o `@` próprio. */
  anchor?: HTMLElement | null;
  finalFocus?: () => HTMLElement | null;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [sourceId, setSourceId] = useState<string>();
  // A busca recomeça a cada abertura, inclusive na feita por código (o `@` digitado, o menu `+`).
  const [shown, setShown] = useState(open);
  if (shown !== open) {
    setShown(open);
    setQuery("");
    setSourceId(undefined);
  }
  const projects = useProjects().data ?? [];
  const spaces = useWorkspaces().data ?? [];
  const siblings = conversation && projectId ? projects.filter(p => p.id !== projectId &&
    spaces.some(w => w.projects.includes(projectId) && w.projects.includes(p.id))) : [];
  const source = siblings.find(p => p.id === sourceId);
  const index = useProjectFileIndex(source?.id, open && !!source);
  const local = useContextSources(projectId, open && !sourceId, query, onPickBot ? bots : undefined, conversation);
  const paths = rankFiles(index.data?.files ?? [], query, 50);
  const groups = sourceId ? contextGroups({ files: [], folders: [], options: source ? paths.map(path => ({
    ref: { kind: "project_file", projectId: source.id, path }, label: `${source.name} · ${path}`,
  })) : [] }, query) : local.groups;
  const matches = sourceId ? [] : siblings.filter(p => textMatcher(query)(p.name));
  const truncated = sourceId ? index.data?.truncated : local.truncated;
  const empty = !sourceId ? local.empty : !source || index.isError ? t("context.failed")
    : index.isPending ? t("delegate.filesLoading") : t("delegate.noReferences");
  const pick = (value: string) => {
    const project = matches.find(p => value === "project:" + p.id);
    if (project) {
      setSourceId(project.id);
      setQuery("");
      return;
    }
    for (const group of groups) {
      const choice = group.items.find(item => item.value === value)?.choice;
      if (!choice) continue;
      if (choice.kind === "bot") onPickBot?.(choice.bot);
      else if (choice.kind === "context") conversation?.add(choice.option);
      else onPick(choice.path);
      return;
    }
  };

  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      {anchor === undefined && <PopoverTrigger
        disabled={!projectId && !onPickBot}
        aria-label={t("delegate.insertReference")}
        title={t("delegate.insertReference")}
        className={className}
      >
        <AtSignIcon aria-hidden className={iconOnly ? "size-4" : "size-3.5"} />
        {!iconOnly && <> <span>{t("delegate.reference")}</span></>}
      </PopoverTrigger>}
      <PopoverContent anchor={anchor} finalFocus={finalFocus} align={anchor === undefined ? undefined : "start"} className="w-[min(28rem,90vw)]">
        <PopoverTitle className="sr-only">{t("delegate.insertReference")}</PopoverTitle>
        {sourceId && <Button className="m-2 self-start text-xs" onClick={() => { setSourceId(undefined); setQuery(""); }}>
          {t("ws.back")} · {source?.name}
        </Button>}
        <Command filter={false} onAction={pick} query={query} onQueryChange={setQuery}>
          <CommandInput aria-label={t("delegate.searchReferences")} placeholder={t("delegate.searchReferencesPlaceholder")} />
          <CommandEmpty>
            {empty}
          </CommandEmpty>
          <CommandList>
            {matches.length > 0 && (
              <CommandGroup>
                <CommandGroupLabel>{t("ws.context")}</CommandGroupLabel>
                {matches.map(p => <CommandItem key={p.id} value={"project:" + p.id} label={p.name}>
                  <FolderIcon aria-hidden className="size-4" />
                  <span className="truncate text-sm">{p.name}</span>
                  <span className="text-muted-fg truncate text-xs">{p.path}</span>
                </CommandItem>)}
              </CommandGroup>
            )}
            {groups.map(({ id, label, name, items }) => (
              <CommandGroup key={id}>
                <CommandGroupLabel>{name ?? t(label)}</CommandGroupLabel>
                {items.map(({ value, choice }) => {
                  if (choice.kind === "bot") {
                    const { bot } = choice;
                    return (
                      <CommandItem key={value} value={value} label={t("bots.mention.ask", { bot: bot.name })}>
                        <EntityAvatar avatar={bot.avatar} name={bot.name} size="xs" />
                        <span className="min-w-0 truncate text-sm">{bot.name}</span>
                        {bot.description && <span className="text-muted-fg min-w-0 truncate text-xs">{bot.description}</span>}
                      </CommandItem>
                    );
                  }
                  if (choice.kind === "context") {
                    const { option } = choice;
                    const Icon = contextIcon(option);
                    return (
                      <CommandItem key={value} value={value} label={option.label}>
                        <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                        <span className="min-w-0 truncate text-sm">{option.label}</span>
                        {option.detail && <span className="text-muted-fg ms-auto max-w-[35%] shrink-0 truncate text-xs">{option.detail}</span>}
                      </CommandItem>
                    );
                  }
                  const folder = choice.path.endsWith("/");
                  const Icon = folder ? FolderIcon : FileIcon;
                  const name = folder ? t("delegate.folderOption", { path: choice.path }) : choice.path;
                  return (
                    <CommandItem key={value} value={value} label={name} aria-label={name}>
                      <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                      <span className="min-w-0 truncate font-mono text-xs">{choice.path}</span>
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
        {!sourceId && local.loading && groups.length > 0 && <p role="status" className="av-shimmer text-muted-fg px-2 pb-1 text-xs">{t("context.searching")}</p>}
        {truncated && <p className="text-muted-fg text-xs">{t("delegate.filesTruncated")}</p>}
      </PopoverContent>
    </Popover>
  );
}
