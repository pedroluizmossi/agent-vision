import { actionCatalog, runAction, type ActionContext } from "./actions";
import { useEffect, useRef } from "react";

// Sinais para componentes que guardam o próprio estado (diálogos com gatilho próprio). As ações
// do catálogo (`lib/actions.ts`) usam estes sinais para abrir esses diálogos. Nada aqui guarda dado
// do daemon.
export type AppCommand = "delegate" | "presets" | "settings" | "toggle-sidebar" | "shortcuts" | "templates" | "stop-all" | "template-vars" | "add-project" | "toggle-panel" | "new-chat" | "help" | "palette" | "setup" | "docbot-analyze" | "bot-wizard" | "bot-run" | "schedule-edit";

const EVENT = "av:command";

type CommandDetail = { command: AppCommand; payload?: unknown };

/** `payload` vai junto para quem escuta (ex.: a tarefa que preenche o Delegar). */
export function runCommand(command: AppCommand, payload?: unknown) {
  const action = actionCatalog().find((def) => def.command === command);
  if (action) {
    runAction(action.id, payload);
    return;
  }
  emitCommand(command, payload);
}

/** Sinal final para os diálogos. Não volta a despachar a ação. */
function emitCommand(command: AppCommand, payload?: unknown) {
  window.dispatchEvent(new CustomEvent<CommandDetail>(EVENT, { detail: { command, payload } }));
}

/** O botão legado que chama runCommand também respeita a disponibilidade da ação. */
export function dialogCommand(command: AppCommand, input: (ctx: ActionContext) => unknown = (ctx) => ctx.payload) {
  return { command, run: (ctx: ActionContext) => emitCommand(command, input(ctx)) };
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

export const isApple = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
