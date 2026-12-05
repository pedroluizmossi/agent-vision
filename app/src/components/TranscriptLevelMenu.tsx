import { useTranslation } from "react-i18next";
import { EyeIcon } from "lucide-react";
import { Menu, MenuContent, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@ui-sdk/react/menu";
import { cx } from "@/lib/cx";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { TRANSCRIPT_LEVELS, type TranscriptLevel } from "@/lib/user-settings";

/**
 * Quanto a conversa mostra (Normal, Pensamento, Detalhado). Grava a preferência "Detalhe da conversa", que vale
 * para todas as conversas, e não só para esta.
 */
export function TranscriptLevelMenu({ className }: { className?: string }) {
  const { t } = useTranslation();
  const level = useUserSettings().transcriptLevel;
  const update = useUpdateUserSettings();
  const label = t("transcript.level");
  return (
    <Menu>
      <MenuTrigger
        aria-label={label}
        title={`${label}: ${t(`transcript.level.${level}`)}`}
        className={cx("text-muted-fg hover:text-fg h-8 gap-1.5 border-transparent bg-transparent px-2 text-xs shadow-none", className)}
      >
        <EyeIcon aria-hidden className="size-3.5" />
        <span>{t(`transcript.level.${level}`)}</span>
      </MenuTrigger>
      <MenuContent className="min-w-44">
        <MenuRadioGroup
          value={level}
          onValueChange={(value) => {
            if (TRANSCRIPT_LEVELS.includes(value as TranscriptLevel)) update({ transcriptLevel: value as TranscriptLevel });
          }}
        >
          {TRANSCRIPT_LEVELS.map((value) => (
            // Escolher um nível já é a ação inteira: o menu fecha, ao contrário do padrão dos itens de rádio.
            <MenuRadioItem key={value} value={value} closeOnSelect>
              <MenuItemIndicator />
              {t(`transcript.level.${value}`)}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
