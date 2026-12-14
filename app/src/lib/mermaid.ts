import { useMemo, useSyncExternalStore } from "react";
import type { DiagramPlugin } from "streamdown";
import type { MermaidConfig } from "@streamdown/mermaid";
import { colorResolver, currentAppearance, subscribeAppearance } from "./appearance";

function theme(): MermaidConfig {
  const root = document.documentElement;
  const colors = colorResolver(document.body);
  try {
    const bg = colors.resolve("--ui-background").hex;
    const fg = colors.resolve("--ui-foreground").hex;
    const surface = colors.resolve("--ui-muted").hex;
    const accent = colors.resolve("--running").hex;
    return {
      theme: "base",
      fontFamily: getComputedStyle(root).fontFamily,
      themeVariables: {
        darkMode: currentAppearance().startsWith("dark|"),
        background: bg, primaryColor: surface, primaryTextColor: fg, primaryBorderColor: accent,
        secondaryColor: surface, tertiaryColor: bg, lineColor: fg, textColor: fg,
        edgeLabelBackground: bg, clusterBkg: bg, clusterBorder: accent,
        actorBkg: surface, actorTextColor: fg, actorBorder: accent, actorLineColor: accent,
        signalColor: fg, signalTextColor: fg, labelTextColor: fg, loopTextColor: fg,
        labelBoxBkgColor: surface, labelBoxBorderColor: accent, stateBkg: surface, stateLabelColor: fg,
      },
    };
  } finally {
    colors.done();
  }
}

// O Streamdown pede a instância de forma síncrona. Só o render, já na área visível,
// precisa baixar o motor e resolver os tokens CSS para cores que o Mermaid aceita.
const diagram: DiagramPlugin = {
  name: "mermaid", type: "diagram", language: "mermaid",
  getMermaid(config) {
    return {
      initialize(next) { config = next; },
      async render(id, chart) {
        const { mermaid } = await import("@streamdown/mermaid");
        const options = { ...theme(), ...config, securityLevel: "strict", startOnLoad: false } as MermaidConfig;
        return mermaid.getMermaid(options).render(id, chart);
      },
    };
  },
};

const idle = () => () => {};
const empty = () => "";

export function useMermaid(text: string) {
  const enabled = text.includes("mermaid") && /(?:`{3}|~~~)[ \t]*mermaid\b/.test(text);
  const observe = enabled && typeof matchMedia !== "undefined";
  const appearance = useSyncExternalStore(observe ? subscribeAppearance : idle, observe ? currentAppearance : empty, empty);
  // Uma nova instância sinaliza ao Streamdown que o SVG precisa das novas cores.
  return useMemo(() => enabled ? { mermaid: { ...diagram } } : undefined, [enabled, appearance]);
}
