import { useEffect } from "react";
import { tauri } from "@/lib/tauri";
import type { AppIcon } from "@/lib/user-settings";

/** O desenho de cada ícone, em `public/app-icons/`. Os PNG do shell (`src-tauri/icons/`) saem dos mesmos arquivos. */
export const appIconUrl = (icon: AppIcon) => `/app-icons/${icon}.${icon === "3d" ? "png" : "svg"}`;

async function tellShell(icon: AppIcon) {
  try {
    await tauri()?.core.invoke("set_app_icon", { name: icon });
  } catch {
    // Um shell antigo não tem o comando.
  }
}

/** Leva o ícone escolhido à aba do navegador e, no app desktop, à janela e à bandeja (`app_icon.rs`). */
export function useAppIcon(icon: AppIcon) {
  useEffect(() => {
    document.querySelector('link[rel="icon"]')?.setAttribute("href", appIconUrl(icon));
    void tellShell(icon);
  }, [icon]);
}
