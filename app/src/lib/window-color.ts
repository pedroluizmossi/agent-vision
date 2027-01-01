import { useEffect } from "react";
import { tauri } from "@/lib/tauri";
import type { UserSettings } from "@/lib/user-settings";

// A cor do fundo do app, guardada pelo shell (`look.rs`) para a janela da próxima abertura já nascer com ela.

/** `#rrggbb` do que a página mostra; `null` se o navegador não souber dizer. */
export function pageColor(): string | null {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return null;
  const probe = document.body.appendChild(document.createElement("span"));
  probe.style.backgroundColor = "var(--ui-background)";
  // A base, para um fundo translúcido (Vidro) virar uma cor inteira.
  const layers = ["Canvas", getComputedStyle(probe).backgroundColor, getComputedStyle(document.documentElement).backgroundColor, getComputedStyle(document.body).backgroundColor];
  probe.remove();
  for (const color of layers) {
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
  }
  const [r = 0, g = 0, b = 0] = context.getImageData(0, 0, 1, 1).data;
  return `#${[r, g, b].map((value) => value.toString(16).padStart(2, "0")).join("")}`;
}

export function useWindowColor(settings: UserSettings) {
  useEffect(() => {
    const desktop = tauri();
    if (!desktop) return;
    let saved: string | null = null;
    const save = () => {
      const color = pageColor();
      if (!color || color === saved) return;
      saved = color;
      // Um shell antigo não tem o comando.
      void desktop.core.invoke("set_window_color", { color }).catch(() => {});
    };
    // Depois da abertura, e só uma vez enquanto alguém passeia pelos temas.
    const timer = setTimeout(save, 1_500);
    const dark = window.matchMedia?.("(prefers-color-scheme: dark)");
    dark?.addEventListener?.("change", save);
    return () => {
      clearTimeout(timer);
      dark?.removeEventListener?.("change", save);
    };
  }, [settings]);
}
