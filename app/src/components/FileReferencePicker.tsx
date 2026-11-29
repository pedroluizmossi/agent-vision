import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { AtSignIcon, FileIcon } from "lucide-react";
import { useProjectFileIndex } from "@/lib/daemon";
import { rankFiles } from "@/lib/file-match";

/** Seletor de arquivo do projeto para referenciar no prompt (`@caminho`). */
export function FileReferencePicker({
  projectId,
  iconOnly = false,
  className = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none",
  open,
  onOpenChange,
  onPick,
}: {
  projectId: string | undefined;
  /** Só o ícone `@` (a caixa de mensagem); o rótulo continua para leitores de tela. */
  iconOnly?: boolean;
  className?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (path: string) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const index = useProjectFileIndex(projectId, open);
  const files = index.data?.files;
  const matches = useMemo(() => rankFiles(files ?? [], query), [files, query]);

  return (
    <Popover open={open} onOpenChange={(next) => {
      if (next) setQuery("");
      onOpenChange(next);
    }}>
      <PopoverTrigger
        disabled={!projectId}
        aria-label={t("delegate.referenceFile")}
        title={t("delegate.referenceFile")}
        className={className}
      >
        <AtSignIcon aria-hidden className={iconOnly ? "size-4" : "size-3.5"} />
        {!iconOnly && <> <span>{t("delegate.file")}</span></>}
      </PopoverTrigger>
      <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
        <PopoverTitle className="sr-only">{t("delegate.referenceFile")}</PopoverTitle>
        <Command filter={false} onAction={(value) => onPick(value)} query={query} onQueryChange={setQuery}
          className="flex min-h-0 flex-col gap-2">
          <CommandInput aria-label={t("delegate.searchFile")} placeholder={t("delegate.searchFilePlaceholder")} />
          <CommandEmpty className="text-muted-fg p-2 text-sm">
            {index.isPending ? t("delegate.filesLoading") : index.isError ? t("delegate.filesError") : t("delegate.noFile")}
          </CommandEmpty>
          <CommandList className="max-h-72 overflow-y-auto">
            {matches.map((path) => (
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
