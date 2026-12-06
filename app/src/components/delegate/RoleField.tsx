import { memo } from "react";
import { useTranslation } from "react-i18next";
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteLabel,
  AutocompleteList,
} from "@ui-sdk/react/autocomplete";
import type { Preset } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { BrandDot } from "@/components/StatusBadge";
import { EntityAvatar } from "@/components/EntityAvatar";

export const RoleField = memo(function RoleField({ role, preset, presets, onChange }: {
  role: string;
  preset: Preset | undefined;
  presets: Preset[];
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  return (
    // A raiz do Autocomplete não renderiza elemento; o div imita o layout do Field.
    <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
      {/* Com um preset já escolhido, o texto é o nome dele: a lista mostra todos para dar para trocar. */}
      <Autocomplete value={role} onValueChange={onChange} openOnFocus filter={preset ? false : undefined}>
        <AutocompleteLabel>{t("delegate.role")}</AutocompleteLabel>
        <AutocompleteInput placeholder={t("delegate.roleExample")} className="w-full" />
        <AutocompleteContent>
          <AutocompleteList>
            {presets.map((p) => (
              <AutocompleteItem
                key={p.id}
                value={p.name}
                // Sem `label`, o campo recebe o texto do item inteiro (nome + descrição) e o preset não casa.
                label={p.name}
                keywords={[p.description, p.agent]}
                className="flex flex-col items-start gap-0.5"
              >
                <span className="flex w-full items-center gap-2">
                  <EntityAvatar avatar={p.avatar} name={p.name} size="xs" />
                  <span className="min-w-0 truncate font-medium">{p.name}</span>
                  <BrandDot brand={AGENT_BRAND[p.agent]} />
                </span>
                {p.description && <span className="text-muted-fg text-xs">{p.description}</span>}
              </AutocompleteItem>
            ))}
          </AutocompleteList>
        </AutocompleteContent>
      </Autocomplete>
      <p data-slot="field-description" className="text-muted-fg text-sm">
        {preset
          ? t("delegate.presetHint", { name: preset.name })
          : t(role.trim() ? "delegate.roleFreeHint" : "delegate.roleHint")}
      </p>
    </div>
  );
});
