import { useTranslation } from "react-i18next";
import { ArrowDownIcon, ArrowUpIcon, CheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { FieldDescription, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { TERMINAL_EFFECTS, type TerminalEffect } from "@/lib/terminal-shader";
import { TerminalShaderField } from "./TerminalShaderField";
import { defineControl } from "@/lib/control-actions";

const terminalEffectUpAction = defineControl("terminalEffectsField.terminalEffectUp", "settings.terminalEffectUp");
const terminalEffectDownAction = defineControl("terminalEffectsField.terminalEffectDown", "settings.terminalEffectDown");


/**
 * Efeitos do terminal: liga vários ao mesmo tempo e escolhe a ordem da cadeia. Os ligados vêm primeiro,
 * na ordem em que são aplicados; os desligados ficam embaixo, na ordem sugerida.
 */
export function TerminalEffectsField({
  effects,
  code,
  onEffectsChange,
  onCodeChange,
}: {
  effects: TerminalEffect[];
  code: string;
  onEffectsChange: (effects: TerminalEffect[]) => void;
  onCodeChange: (code: string) => void;
}) {
  const { t } = useTranslation();
  const rows = [...effects, ...TERMINAL_EFFECTS.filter((effect) => !effects.includes(effect))];

  const toggle = (effect: TerminalEffect, on: boolean) =>
    onEffectsChange(on ? [...effects, effect] : effects.filter((e) => e !== effect));
  const move = (index: number, by: -1 | 1) => {
    const next = [...effects];
    [next[index], next[index + by]] = [next[index + by], next[index]];
    onEffectsChange(next);
  };

  return (
    <FieldSet>
      <FieldLegend>{t("settings.terminalEffects")}</FieldLegend>
      <FieldDescription>{t("settings.terminalEffectsDescription")}</FieldDescription>
      <ul className="border-line divide-line flex flex-col divide-y rounded-md border">
        {rows.map((effect) => {
          const index = effects.indexOf(effect);
          const on = index >= 0;
          const name = t(`settings.terminalEffect.${effect}`);
          return (
            <li key={effect} className="flex items-center gap-2 px-2 py-1.5 text-sm">
              <label data-slot="label" className="flex flex-1 items-center gap-2">
                <Checkbox checked={on} onCheckedChange={(v) => toggle(effect, v === true)}>
                  <CheckboxIndicator>
                    <CheckIcon aria-hidden="true" />
                  </CheckboxIndicator>
                </Checkbox>
                {name}
              </label>
              {on && (
                <>
                  <span className="text-muted-fg text-xs tabular-nums">{t("settings.terminalEffectStep", { step: index + 1 })}</span>
                  <Button
                    aria-label={t("settings.terminalEffectUp", { name })}
                    {...terminalEffectUpAction.button(() => move(index, -1), { disabled: index === 0 })}
                    className="size-7 p-0"
                  >
                    <ArrowUpIcon aria-hidden="true" className="size-3.5" />
                  </Button>
                  <Button
                    aria-label={t("settings.terminalEffectDown", { name })}
                    {...terminalEffectDownAction.button(() => move(index, 1), { disabled: index === effects.length - 1 })}
                    className="size-7 p-0"
                  >
                    <ArrowDownIcon aria-hidden="true" className="size-3.5" />
                  </Button>
                </>
              )}
            </li>
          );
        })}
      </ul>
      {effects.includes("status") && <FieldDescription>{t("settings.terminalEffectStatusHint")}</FieldDescription>}
      {effects.includes("custom") && <TerminalShaderField value={code} onChange={onCodeChange} />}
    </FieldSet>
  );
}
