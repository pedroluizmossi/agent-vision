import { useTranslation } from "react-i18next";
import { LinksToStore } from "@/components/settings/custom";
import { SettingRows } from "@/components/settings/SettingRow";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";

const BLOCKS = [
  { id: "language", ids: ["language"] },
  { id: "theme", ids: ["theme", "preset"] },
  { id: "tasks", ids: ["notifications", "notifyChannel", "notifyPermission", "notifyTest"] },
] as const;

/**
 * Passo 1: idioma, tema e avisos. As linhas são as das Configurações (Geral, Aparência e Notificações) e
 * valem na hora, inclusive o idioma do próprio assistente. Não depende do daemon.
 */
export function PreferencesStep() {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  return (
    <div className="flex flex-col gap-6">
      {BLOCKS.map((block) => (
        <section key={block.id} aria-labelledby={`setup-preferences-${block.id}`} className="flex flex-col gap-2">
          <h4 id={`setup-preferences-${block.id}`} className="text-sm font-medium">{t(`settings.block.${block.id}`)}</h4>
          <LinksToStore value={false}><SettingRows ids={block.ids} settings={settings} update={update} /></LinksToStore>
        </section>
      ))}
      <p className="text-muted-fg text-xs">{t("setup.preferences.more")}</p>
    </div>
  );
}
