import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  Menu, MenuContent, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger,
} from "@ui-sdk/react/menu";
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, UserRoundIcon } from "lucide-react";
import { AGENT_LABEL, type Autonomy, type Preset } from "@/api";
import { AUTONOMIES } from "@/lib/autonomy";
import { cx } from "@/lib/cx";

/**
 * O agent salvo de um chat novo. A autonomia só se escolhe em "Sem preset", no submenu dele: o agent salvo já traz a
 * própria, e o menu não a mostra.
 */
export function PresetMenu({ presets, value, missing, autonomy, onPreset, onNone }: {
  presets: Preset[];
  /** O id escolhido; `null` é "Sem preset". */
  value: string | null;
  /** O escolhido não existe mais. */
  missing: boolean;
  /** A que vale sem preset. */
  autonomy: Autonomy;
  onPreset: (id: string) => void;
  onNone: (autonomy: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const preset = presets.find((p) => p.id === value);
  const level = t(`delegate.autonomy.${autonomy}`);
  const summary = value ? preset?.name ?? t("chat.preset") : `${t("chat.noPreset")} · ${level}`;
  return (
    <Menu>
      <MenuTrigger
        render={<Button />}
        aria-label={`${t("chat.preset")}: ${summary}`}
        title={preset?.description || t("chat.preset")}
        className={cx(
          "h-6 max-w-64 min-w-0 gap-1 border-transparent bg-transparent px-0 text-xs shadow-none",
          missing ? "text-cancelled" : preset ? "text-primary" : "text-muted-fg hover:text-fg",
        )}
      >
        <UserRoundIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 truncate">{summary}</span>
        <ChevronDownIcon aria-hidden className="size-3 shrink-0" />
      </MenuTrigger>
      <MenuContent align="end" className="min-w-64">
        <MenuSub>
          <MenuSubTrigger>
            {!value && <CheckIcon aria-hidden className="size-4 shrink-0" />}
            <span className="flex-1">{t("chat.noPreset")}</span>
            <span className="text-muted-fg text-xs">{level}</span>
            <ChevronRightIcon aria-hidden className="size-3.5" />
          </MenuSubTrigger>
          <MenuSubContent className="min-w-52">
            <MenuRadioGroup value={value ? "" : autonomy} onValueChange={(next) => onNone(next as Autonomy)}>
              {AUTONOMIES.map((a) => (
                <MenuRadioItem key={a} value={a} closeOnSelect>
                  <MenuItemIndicator />
                  <span className="flex flex-col">
                    {t(`delegate.autonomy.${a}`)}
                    <span className="text-muted-fg max-w-64 text-xs whitespace-normal">{t(`delegate.autonomyHint.${a}`)}</span>
                  </span>
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuSubContent>
        </MenuSub>
        {presets.length > 0 && <MenuSeparator />}
        <MenuRadioGroup value={value ?? ""} onValueChange={(next) => typeof next === "string" && onPreset(next)}>
          {presets.map((p) => (
            <MenuRadioItem key={p.id} value={p.id} closeOnSelect>
              <MenuItemIndicator />
              <span className="flex flex-col">
                {p.name}
                <span className="text-muted-fg text-xs">{[AGENT_LABEL[p.agent], p.model, p.effort].filter(Boolean).join(" · ")}</span>
              </span>
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
