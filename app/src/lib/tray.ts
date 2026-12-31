import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { tauri } from "@/lib/tauri";

/** O ícone na bandeja do sistema (`tray.rs`), que existe enquanto a preferência `closeToTray` estiver ligada. */
export function useTray(enabled: boolean, language: string) {
  const { t } = useTranslation();
  const before = useRef(enabled);
  useEffect(() => {
    const desktop = tauri();
    const changed = before.current !== enabled;
    before.current = enabled;
    if (!desktop || (!enabled && !changed)) return;
    void desktop.core.invoke<boolean>("tray_set", { enabled, show: t("tray.show"), quit: t("tray.quit") })
      .catch(() => false)
      .then((on) => {
        // Só para quem acabou de ligar: a cada abertura seria repetição.
        if (enabled && changed && on !== true) toast.warning(t("settings.closeToTrayMissing"));
      });
  }, [enabled, language, t]);
}

/** Esconde a janela; `false` se não havia bandeja, e então ela fecha como sempre. */
export async function hideToTray(): Promise<boolean> {
  try {
    return (await tauri()?.core.invoke<boolean>("tray_hide")) === true;
  } catch {
    return false;
  }
}
