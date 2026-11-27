import { useEffect, useRef } from "react";

// Ações que a paleta e os atalhos disparam em componentes que guardam o próprio estado
// (diálogos com gatilho próprio). Só sinaliza: nada aqui guarda dado do daemon.
export type AppCommand = "delegate" | "presets" | "settings" | "toggle-sidebar" | "shortcuts" | "templates" | "stop-all" | "template-vars" | "add-project" | "toggle-panel" | "new-chat" | "help";

const EVENT = "av:command";

type CommandDetail = { command: AppCommand; payload?: unknown };

/** `payload` vai junto para quem escuta (ex.: a tarefa que preenche o Delegar). */
export function runCommand(command: AppCommand, payload?: unknown) {
  window.dispatchEvent(new CustomEvent<CommandDetail>(EVENT, { detail: { command, payload } }));
}

export function useCommand(command: AppCommand, handler: (payload?: unknown) => void) {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    const listener = (event: Event) => {
      const detail = (event as CustomEvent<CommandDetail>).detail;
      if (detail.command === command) latest.current(detail.payload);
    };
    window.addEventListener(EVENT, listener);
    return () => window.removeEventListener(EVENT, listener);
  }, [command]);
}

/** Atalhos de uma tecla e sequências (`g h`). Teclas usadas aqui e nos gatilhos dos diálogos. */
export const SHORTCUTS = [
  { keys: ["mod+k"], action: "palette" },
  { keys: ["?"], action: "shortcuts" },
  { keys: ["n"], action: "delegate" },
  { keys: ["g", "h"], action: "home" },
  { keys: ["g", "b"], action: "board" },
  { keys: ["g", "s"], action: "sessions" },
  { keys: ["["], action: "toggleSidebar" },
  { keys: ["mod+j"], action: "togglePanel" },
] as const;

export type ShortcutAction = (typeof SHORTCUTS)[number]["action"];

/**
 * Teclas do quadro, só para a ajuda (`?`): quem trata é o próprio `Board`. Ficam fora de
 * `SHORTCUTS` para não entrar no `createSequenceMatcher`. Cada item lista teclas alternativas.
 */
export const BOARD_SHORTCUTS = [
  { keys: ["j", "↓"], action: "boardDown" },
  { keys: ["k", "↑"], action: "boardUp" },
  { keys: ["h", "←"], action: "boardLeft" },
  { keys: ["l", "→"], action: "boardRight" },
  { keys: ["Enter"], action: "boardOpen" },
  { keys: ["x"], action: "boardSelect" },
  { keys: ["Esc"], action: "boardClear" },
] as const;

/** Onde digitar não pode disparar atalho de uma tecla. */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target.closest("[contenteditable=''], [contenteditable='true'], .monaco-editor, .xterm")) return true;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
}

/**
 * Lê teclas soltas (sem Ctrl/Alt/Meta) fora de campos de texto e devolve a ação quando uma
 * sequência de `SHORTCUTS` fecha. `g` espera a segunda tecla por até 1,5 s.
 */
export function createSequenceMatcher(timeoutMs = 1500) {
  let pending: string | null = null;
  let since = 0;
  return (key: string, now: number): ShortcutAction | null => {
    const prefix = pending && now - since <= timeoutMs ? pending : null;
    pending = null;
    for (const shortcut of SHORTCUTS) {
      const keys = shortcut.keys as readonly string[];
      if (keys[0] === "mod+k") continue;
      if (keys.length === 1 && !prefix && keys[0] === key) return shortcut.action;
      if (keys.length === 2 && prefix === keys[0] && keys[1] === key) return shortcut.action;
    }
    if (SHORTCUTS.some((s) => s.keys.length === 2 && s.keys[0] === key)) {
      pending = key;
      since = now;
    }
    return null;
  };
}

/** Texto das teclas para mostrar: `mod` vira ⌘ no macOS e Ctrl nos outros. */
export function formatKeys(keys: readonly string[], apple: boolean): string[] {
  return keys.map((key) =>
    key
      .split("+")
      .map((part) => (part === "mod" ? (apple ? "⌘" : "Ctrl") : part.length === 1 ? part.toUpperCase() : part))
      .join(apple ? "" : "+"),
  );
}

export const isApple = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
