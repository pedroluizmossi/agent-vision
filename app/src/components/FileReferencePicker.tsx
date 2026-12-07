import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Command, CommandEmpty, CommandGroup, CommandGroupLabel, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { AtSignIcon, FileIcon } from "lucide-react";
import type { Bot } from "@/api";
import { useProjectFileIndex } from "@/lib/daemon";
import { rankFiles } from "@/lib/file-match";
import { EntityAvatar } from "./EntityAvatar";

/** O valor de um bot na lista: não confunde com um caminho. */
const BOT_VALUE = "\u0000bot:";

/**
 * Seletor de arquivo do projeto para referenciar no prompt (`@caminho`). Com `onPickBot` (a conversa, issue #57), os
 * bots vêm numa seção à parte, antes dos arquivos, com o rosto: escolher um faz a mensagem virar um pedido a ele.
 */
export function FileReferencePicker({
  projectId,
  iconOnly = false,
  className = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none",
  open,
  onOpenChange,
  onPick,
  bots,
  onPickBot,
}: {
  projectId: string | undefined;
  /** Só o ícone `@` (a caixa de mensagem); o rótulo continua para leitores de tela. */
  iconOnly?: boolean;
  className?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (path: string) => void;
  bots?: Bot[];
  onPickBot?: (bot: Bot) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const index = useProjectFileIndex(projectId, open);
  const files = index.data?.files;
  const matches = useMemo(() => rankFiles(files ?? [], query), [files, query]);
  const botMatches = useMemo(() => {
    const q = query.trim().toLowerCase();
    return onPickBot ? (bots ?? []).filter((bot) => !q || bot.name.toLowerCase().includes(q)) : [];
  }, [bots, onPickBot, query]);
  const pick = (value: string) => {
    if (value.startsWith(BOT_VALUE)) {
      const bot = bots?.find((b) => BOT_VALUE + b.id === value);
      if (bot) onPickBot?.(bot);
      return;
    }
    onPick(value);
  };

  return (
    <Popover open={open} onOpenChange={(next) => {
      if (next) setQuery("");
      onOpenChange(next);
    }}>
      <PopoverTrigger
        disabled={!projectId && !onPickBot}
        aria-label={t("delegate.referenceFile")}
        title={t("delegate.referenceFile")}
        className={className}
      >
        <AtSignIcon aria-hidden className={iconOnly ? "size-4" : "size-3.5"} />
        {!iconOnly && <> <span>{t("delegate.file")}</span></>}
      </PopoverTrigger>
      <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
        <PopoverTitle className="sr-only">{t("delegate.referenceFile")}</PopoverTitle>
        <Command filter={false} onAction={pick} query={query} onQueryChange={setQuery}
          className="flex min-h-0 flex-col gap-2">
          <CommandInput aria-label={t("delegate.searchFile")} placeholder={t("delegate.searchFilePlaceholder")} />
          <CommandEmpty className="text-muted-fg p-2 text-sm">
            {/* Sem projeto a busca de arquivos fica desligada e o Query continua `pending` para sempre. */}
            {projectId && index.isPending ? t("delegate.filesLoading") : index.isError ? t("delegate.filesError") : t("delegate.noFile")}
          </CommandEmpty>
          <CommandList className="max-h-72 overflow-y-auto">
            {botMatches.length > 0 ? (
              <>
                {/* Os bots vêm antes: os arquivos de um projeto são centenas e esconderiam a seção. */}
                <CommandGroup>
                  <CommandGroupLabel className="text-muted-fg px-2 py-1 text-xs">{t("bots.mention.bots")}</CommandGroupLabel>
                  {botMatches.map((bot) => (
                    <CommandItem key={bot.id} value={BOT_VALUE + bot.id} label={t("bots.mention.ask", { bot: bot.name })}>
                      <EntityAvatar avatar={bot.avatar} name={bot.name} size="xs" />
                      <span className="min-w-0 truncate text-sm">{bot.name}</span>
                      {bot.description && <span className="text-muted-fg min-w-0 truncate text-xs">{bot.description}</span>}
                    </CommandItem>
                  ))}
                </CommandGroup>
                {matches.length > 0 && (
                  <CommandGroup>
                    <CommandGroupLabel className="text-muted-fg px-2 py-1 text-xs">{t("bots.mention.files")}</CommandGroupLabel>
                    {matches.map((path) => (
                      <CommandItem key={path} value={path} label={path}>
                        <FileIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                        <span className="min-w-0 truncate font-mono text-xs">{path}</span>
                      </CommandItem>
                    ))}
                  </CommandGroup>
                )}
              </>
            ) : matches.map((path) => (
              <CommandItem key={path} value={path} label={path}>
                <FileIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                <span className="min-w-0 truncate font-mono text-xs">{path}</span>
              </CommandItem>
            ))}
          </CommandList>
        </Command>
        {index.data?.truncated && <p className="text-muted-fg text-xs">{t("delegate.filesTruncated")}</p>}
      </PopoverContent>
    </Popover>
  );
}
