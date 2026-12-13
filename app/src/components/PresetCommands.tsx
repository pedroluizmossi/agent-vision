import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, PlusIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { AgentKind, Autonomy } from "@/api";
import { defineControl } from "@/lib/control-actions";

const commandsAddAction = defineControl("presetCommands.commandsAdd", "presets.commandsAdd");


/** `*`: qualquer comando (a mesma marca do daemon, `ANY_COMMAND`). */
export const ANY_COMMAND = "*";

/** Sugestões de comandos comuns; qualquer outro nome de programa entra pelo campo. */
const SUGGESTED = ["gh", "az", "git", "glab", "npm", "pnpm", "cargo", "docker", "kubectl", "python3"];

/** O mesmo formato que o daemon aceita (`validate_commands`): só o nome do programa. */
const VALID = /^[A-Za-z0-9_+][A-Za-z0-9._+-]{0,63}$/;

/**
 * Comandos de terminal que as tarefas do preset rodam sem pedir aprovação. Liberar um comando num preset só
 * leitura sobe a autonomia para "Pode editar" (`onAutonomy`): comando não roda só lendo, e o daemon faz o mesmo
 * ao salvar.
 */
export function PresetCommands({ commands, agent, autonomy, onChange, onAutonomy }: {
  commands: string[];
  agent: AgentKind;
  autonomy: Autonomy;
  onChange: (next: string[]) => void;
  onAutonomy: (next: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const [custom, setCustom] = useState("");
  const [raised, setRaised] = useState(false);
  const any = commands.includes(ANY_COMMAND);
  const rows = [...SUGGESTED, ...commands.filter((c) => c !== ANY_COMMAND && !SUGGESTED.includes(c))];

  const commit = (next: string[]) => {
    onChange(next);
    if (next.length > 0 && autonomy === "read_only") {
      onAutonomy("edit");
      setRaised(true);
    }
  };
  const toggle = (name: string, on: boolean) =>
    commit(on ? [...commands.filter((c) => c !== name), name] : commands.filter((c) => c !== name));
  const name = custom.trim();
  const customInvalid = name !== "" && (name === ANY_COMMAND || !VALID.test(name));
  const add = () => {
    if (name === "" || customInvalid) return;
    if (!commands.includes(name)) commit([...commands, name]);
    setCustom("");
  };

  const hint =
    autonomy === "full"
      ? t("presets.commandsFull")
      : agent === "codex"
        ? t("presets.commandsCodex")
        : agent === "omp"
          ? t("presets.commandsOmp")
          : t("presets.commandsHint");

  return (
    <FieldSet>
      <FieldLegend>{t("presets.commands")}</FieldLegend>
      <FieldDescription>{hint}</FieldDescription>
      {(raised || (autonomy === "read_only" && commands.length > 0)) && (
        <p role="note" className="text-cancelled text-xs">{t("presets.commandsRaised")}</p>
      )}
      <label className="flex items-start justify-between gap-4 text-sm">
        <span className="flex min-w-0 flex-col gap-0.5">
          <span>{t("presets.commandsAny")}</span>
          <span className="text-muted-fg text-xs">{t("presets.commandsAnyHint")}</span>
        </span>
        <Switch checked={any} onCheckedChange={(on) => commit(on ? [ANY_COMMAND] : [])}>
          <SwitchThumb />
        </Switch>
      </label>
      {!any && (
        <>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            {rows.map((row) => (
              <label key={row} className="flex items-center gap-2 text-sm">
                <Checkbox checked={commands.includes(row)} onCheckedChange={(v) => toggle(row, v === true)}>
                  <CheckboxIndicator>
                    <CheckIcon aria-hidden="true" />
                  </CheckboxIndicator>
                </Checkbox>
                <span className="font-mono">{row}</span>
              </label>
            ))}
          </div>
          <div className="flex items-start gap-2">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <Input
                aria-label={t("presets.commandsCustom")}
                aria-invalid={customInvalid || undefined}
                placeholder={t("presets.commandsCustomPlaceholder")}
                value={custom}
                onValueChange={setCustom}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    add();
                  }
                }}
                className="font-mono"
              />
              {customInvalid && <p role="alert" className="text-failed text-xs">{t("presets.commandsInvalid")}</p>}
            </div>
            <Button {...commandsAddAction.button(add, { disabled: name === "" || customInvalid })}>
              <PlusIcon aria-hidden="true" />
              {t("presets.commandsAdd")}
            </Button>
          </div>
        </>
      )}
    </FieldSet>
  );
}
