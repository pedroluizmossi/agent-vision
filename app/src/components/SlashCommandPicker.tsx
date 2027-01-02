// O menu de comandos de barra do campo da conversa: abre com a `/` no campo vazio ou pelo botão, e o escolhido vai
// para o começo da mensagem, e fica entre os recentes desta CLI. A lista junta a que a CLI informou (`lib/slash-commands.ts`) e os do
// agent-vision (`lib/chat-commands.ts`), que valem com qualquer CLI.
import { useCallback, useMemo, useRef, useState, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { Command, CommandEmpty, CommandGroup, CommandGroupLabel, CommandInput, CommandItem, CommandList } from "@ui-sdk/react/command";
import { Popover, PopoverContent, PopoverTitle } from "@ui-sdk/react/popover";
import type { AgentKind } from "@/api";
import { type MenuCommand, groupCommands, recentCommands, rememberCommand, typedSlash, withCommand } from "@/lib/slash-commands";

function SlashCommandPicker({ agent, commands, open, onOpenChange, onPick, anchor, finalFocus }: {
  agent: AgentKind;
  commands: readonly MenuCommand[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (command: string) => void;
  /** O botão `+` do campo, onde o menu abre. */
  anchor: HTMLElement | null;
  finalFocus: () => HTMLElement | null;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  // A busca recomeça a cada abertura, inclusive na feita por código (a `/` digitada, o menu `+`).
  const [shown, setShown] = useState(open);
  if (shown !== open) {
    setShown(open);
    setQuery("");
  }
  // O Codex tem estes como pedidos do servidor, sem descrição.
  const known = useCallback((name: string) => (name === "compact" || name === "review" ? t(`composer.command.${name}`) : undefined), [t]);
  // Lidos ao abrir: a ordem não muda com o menu na tela.
  const recent = useMemo(() => (open ? recentCommands(agent) : []), [agent, open]);
  const groups = useMemo(() => {
    const { recent: used, own: ours, commands: own, skills } = groupCommands(commands, recent, query, (c) => c.description ?? known(c.name) ?? "");
    return [
      { id: "recent", label: t("composer.commandsRecent"), items: used },
      { id: "ours", label: t("composer.commandsOurs"), items: ours },
      { id: "commands", label: t("composer.commandsOwn"), items: own },
      { id: "skills", label: t("composer.commandsSkills"), items: skills },
    ].filter((group) => group.items.length > 0);
  }, [commands, recent, query, known, t]);
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverContent anchor={anchor} finalFocus={finalFocus} align="start" className="w-[min(34rem,90vw)]">
        <PopoverTitle className="sr-only">{t("composer.commands")}</PopoverTitle>
        <Command filter={false} onAction={(value) => onPick(value)} query={query} onQueryChange={setQuery}>
          <CommandInput aria-label={t("composer.searchCommand")} placeholder={t("composer.searchCommandPlaceholder")} />
          <CommandEmpty>{t("composer.noCommand")}</CommandEmpty>
          <CommandList>
            {groups.map(({ id, label, items }) => (
              <CommandGroup key={id}>
                <CommandGroupLabel>{label}</CommandGroupLabel>
                {items.map(({ name, description = known(name) }) => (
                  <CommandItem key={name} value={name} label={`/${name}`} title={description}>
                    <span className="max-w-[60%] shrink-0 truncate font-mono text-xs">/{name}</span>
                    {description && <span className="text-muted-fg min-w-0 truncate text-xs">{description}</span>}
                  </CommandItem>
                ))}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/**
 * Liga o menu ao campo: `detect` abre com a `/` digitada no campo vazio; escolher põe `/comando ` no começo e
 * devolve o foco. Sem comandos (a CLI ainda não informou), não há menu.
 */
export function useSlashCommands(
  agent: AgentKind,
  commands: readonly MenuCommand[],
  text: string,
  setText: (text: string) => void,
  outer: Ref<HTMLTextAreaElement> | undefined,
  anchor: HTMLElement | null,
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
    /** Abre pelo menu `+`; sem comandos, não há o que abrir. */
    show: enabled ? () => setOpen(true) : undefined,
    picker: enabled ? (
      <SlashCommandPicker
        agent={agent}
        commands={commands}
        open={open}
        onOpenChange={setOpen}
        anchor={anchor}
        finalFocus={() => field.current}
        onPick={(command) => {
          rememberCommand(agent, command);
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
