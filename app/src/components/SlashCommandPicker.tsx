// O menu de comandos de barra do campo da conversa: abre com a `/` no campo vazio ou pelo botão, e o escolhido vai
// para o começo da mensagem. A lista é a que a CLI informou (`lib/slash-commands.ts`).
import { useMemo, useRef, useState, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { SlashIcon, TerminalIcon } from "lucide-react";
import { rankCommands, typedSlash, withCommand } from "@/lib/slash-commands";

function SlashCommandPicker({ commands, open, onOpenChange, onPick, className }: {
  commands: readonly string[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (command: string) => void;
  className?: string;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const matches = useMemo(() => rankCommands(commands, query), [commands, query]);
  return (
    <Popover open={open} onOpenChange={(next) => {
      if (next) setQuery("");
      onOpenChange(next);
    }}>
      <PopoverTrigger aria-label={t("composer.commands")} title={t("composer.commandsHint")} className={className}>
        <SlashIcon aria-hidden className="size-4" />
      </PopoverTrigger>
      <PopoverContent className="flex w-[min(24rem,90vw)] flex-col gap-2">
        <PopoverTitle className="sr-only">{t("composer.commands")}</PopoverTitle>
        <Command filter={false} onAction={(value) => onPick(value)} query={query} onQueryChange={setQuery}
          className="flex min-h-0 flex-col gap-2">
          <CommandInput aria-label={t("composer.searchCommand")} placeholder={t("composer.searchCommandPlaceholder")} />
          <CommandEmpty className="text-muted-fg p-2 text-sm">{t("composer.noCommand")}</CommandEmpty>
          <CommandList className="max-h-72 overflow-y-auto">
            {matches.map((command) => (
              <CommandItem key={command} value={command} label={`/${command}`}>
                <TerminalIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                <span className="min-w-0 truncate font-mono text-xs">/{command}</span>
              </CommandItem>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/**
 * Liga o menu ao campo: `detect` abre com a `/` digitada no campo vazio; escolher põe `/comando ` no começo e
 * devolve o foco. Sem comandos (outro agent, ou a CLI ainda não informou), não há menu.
 */
export function useSlashCommands(
  commands: readonly string[],
  text: string,
  setText: (text: string) => void,
  outer?: Ref<HTMLTextAreaElement>,
  className?: string,
) {
  const field = useRef<HTMLTextAreaElement | null>(null);
  const [open, setOpen] = useState(false);
  const enabled = commands.length > 0;
  return {
    ref: (el: HTMLTextAreaElement | null) => {
      field.current = el;
      if (typeof outer === "function") outer(el);
      else if (outer) (outer as { current: HTMLTextAreaElement | null }).current = el;
    },
    detect: (value: string) => {
      if (enabled && typedSlash(text, value)) setOpen(true);
    },
    picker: enabled ? (
      <SlashCommandPicker
        commands={commands}
        open={open}
        onOpenChange={setOpen}
        className={className}
        onPick={(command) => {
          const next = withCommand(text, command);
          setText(next);
          setOpen(false);
          requestAnimationFrame(() => {
            field.current?.focus();
            field.current?.setSelectionRange(next.length, next.length);
          });
        }}
      />
    ) : null,
  };
}
