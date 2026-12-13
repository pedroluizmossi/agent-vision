import { useEffect, useRef, useSyncExternalStore } from "react";
import type { LucideIcon } from "lucide-react";
import {
  GLOBAL_SCOPE,
  bindingsFor,
  chordOf,
  isModified,
  matchBindings,
  type Binding,
  type Chord,
  type Keymap,
  type Scope,
} from "@/lib/keymap";

/**
 * Ações do app, no papel das `AnAction` do IntelliJ: um catálogo estático (`defineActions`) com
 * nome, ícone, atalho padrão e escopo, e quem trata cada uma. A paleta, a ajuda do `?` e a tela de
 * atalhos leem daqui; um único listener de teclado (`useShortcutDispatcher`) dispara os atalhos.
 */
export type ActionCategory = "go" | "view" | "tasks" | "help" | "board" | "window" | "services";

/** Onde o foco está quando a tecla chega: campo de texto, editor (Monaco) ou terminal (xterm). */
export type TargetKind = "input" | "editor" | "terminal";

export interface ActionContext {
  pathname: string;
  params: Record<string, string>;
  /** Do foco para fora, terminando em `global`. */
  scopes: Scope[];
  navigate: (to: string) => void;
  /** A tecla que disparou, quando veio do teclado. */
  event?: KeyboardEvent;
  payload?: unknown;
}

/** `false` diz que a ação não se aplica agora: a tecla segue para o próximo candidato (ou para a página). */
export type ActionHandler = (ctx: ActionContext) => void | boolean;

export interface ActionDef {
  id: string;
  /** Chave i18n do nome (paleta e tela de atalhos). */
  title: string;
  /** Rótulo externo em texto puro, sem interpretação como chave do i18n. */
  label?: string;
  /** Chave i18n da descrição na ajuda do `?`; padrão: o nome. */
  description?: string;
  icon?: LucideIcon;
  category: ActionCategory;
  keywords?: string[];
  /** Atalhos padrão; o usuário muda em Configurações → Atalhos. */
  keys?: string[];
  scope?: Scope;
  /** Com o foco num campo, no editor ou no terminal, o atalho só vale se estiver aqui. */
  allowIn?: TargetKind[];
  /** Vale com um diálogo aberto. */
  inDialog?: boolean;
  /** Vale mesmo com os atalhos desligados nas preferências (a paleta). */
  always?: boolean;
  /** Aparece na paleta; padrão: sim, quando tem quem trate. */
  palette?: boolean;
  /** Exige um alvo explícito. Não oferece atalho sem ele. */
  contextual?: boolean;
  run?: ActionHandler;
  enabled?: (ctx: ActionContext) => boolean;
}

const catalog = new Map<string, ActionDef>();
const handlers = new Map<string, Array<{ run: ActionHandler; enabled?: (ctx: ActionContext) => boolean }>>();
const listeners = new Set<() => void>();
let version = 0;

function changed() {
  version += 1;
  listeners.forEach((listener) => listener());
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** Acrescenta (ou substitui, pelo id) definições ao catálogo. */
export function defineActions(defs: readonly ActionDef[]) {
  for (const def of defs) catalog.set(def.id, def);
  changed();
}

/** Registra uma contribuição só enquanto a autorização do plugin estiver ativa. */
export function registerPluginAction(id: string, label: string) {
  const def: ActionDef = { id, label, title: "plugins.title", palette: false, category: "view" };
  defineActions([def]);
  return () => {
    if (catalog.get(id) === def) {
      catalog.delete(id);
      changed();
    }
  };
}

export function actionCatalog(): ActionDef[] {
  return [...catalog.values()].filter((def) => !def.contextual);
}

export function getAction(id: string): ActionDef | undefined {
  return catalog.get(id);
}

/** O catálogo, atualizado quando algo é definido ou alguém passa a tratar uma ação. */
export function useActionCatalog(): ActionDef[] {
  useSyncExternalStore(subscribe, () => version);
  return actionCatalog();
}

function handlerOf(id: string) {
  const stack = handlers.get(id);
  if (stack?.length) return stack[stack.length - 1];
  const def = catalog.get(id);
  return def?.run ? { run: def.run, enabled: def.enabled } : undefined;
}

export function hasHandler(id: string): boolean {
  return !!handlerOf(id);
}

/**
 * Trata a ação enquanto o componente está montado. O último a montar tem a vez (o editor em foco
 * pode assumir `editor.save`, por exemplo).
 */
export function useActionHandler(id: string, run: ActionHandler, enabled?: (ctx: ActionContext) => boolean) {
  const latest = useRef({ run, enabled });
  latest.current = { run, enabled };
  const hasEnabled = !!enabled;
  useEffect(() => {
    const entry = {
      run: (ctx: ActionContext) => latest.current.run(ctx),
      enabled: hasEnabled ? (ctx: ActionContext) => latest.current.enabled?.(ctx) ?? true : undefined,
    };
    const stack = handlers.get(id) ?? [];
    handlers.set(id, [...stack, entry]);
    changed();
    return () => {
      handlers.set(id, (handlers.get(id) ?? []).filter((e) => e !== entry));
      changed();
    };
  }, [id, hasEnabled]);
}

interface RouteSource {
  pathname: string;
  params: Record<string, string>;
  navigate: (to: string) => void;
}

let route: RouteSource = { pathname: "/", params: {}, navigate: () => {} };

/** O shell informa a rota atual e como navegar; as ações recebem isso no contexto. */
export function setActionRoute(next: RouteSource) {
  route = next;
}

const ROUTE_SCOPES: Array<[RegExp, Scope]> = [[/^\/board(\/|$)/, "board"]];

/** Escopos do elemento para fora (`data-scope`), depois o da rota e o global. */
export function scopesFrom(element: Element | null, pathname: string): Scope[] {
  const scopes: Scope[] = [];
  for (let el = element?.closest("[data-scope]"); el; el = el.parentElement?.closest("[data-scope]")) {
    const scope = el.getAttribute("data-scope");
    if (scope && !scopes.includes(scope)) scopes.push(scope);
  }
  for (const [pattern, scope] of ROUTE_SCOPES) {
    if (pattern.test(pathname) && !scopes.includes(scope)) scopes.push(scope);
  }
  scopes.push(GLOBAL_SCOPE);
  return scopes;
}

export function actionContext(extra: Partial<ActionContext> = {}): ActionContext {
  const focused = document.activeElement instanceof Element ? document.activeElement : null;
  return { ...route, scopes: scopesFrom(focused, route.pathname), ...extra };
}

/** Roda a ação pelo id (paleta, botões, `runCommand`). Devolve se alguém tratou. */
export function runAction(id: string, payload?: unknown): boolean {
  const handler = handlerOf(id);
  if (!handler) return false;
  const ctx = actionContext({ payload });
  if (handler.enabled && !handler.enabled(ctx)) return false;
  return handler.run(ctx) !== false;
}

export function isActionEnabled(id: string, payload?: unknown): boolean {
  const handler = handlerOf(id);
  if (!handler) return false;
  return !handler.enabled || handler.enabled(actionContext({ payload }));
}

export function targetKind(target: EventTarget | null): TargetKind | null {
  if (!(target instanceof HTMLElement)) return null;
  if (target.closest(".xterm")) return "terminal";
  if (target.closest(".monaco-editor")) return "editor";
  if (target.isContentEditable || target.closest("[contenteditable=''], [contenteditable='true']")) return "input";
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" ? "input" : null;
}

const MODAL = "dialog[open], [role='dialog'], [role='alertdialog']";
// Menus e listas abertas usam letras soltas para a busca por digitação.
const POPUP = "[role='menu'], [aria-haspopup][aria-expanded='true']";

export interface ShortcutConfig {
  keymap: Keymap;
  /** Liga/desliga geral; ações `always` continuam valendo. */
  enabled: boolean;
}

let shortcutConfig: ShortcutConfig = { keymap: {}, enabled: true };
const configListeners = new Set<() => void>();

/** O shell passa as preferências (keymap e liga/desliga) para o despacho e para quem mostra teclas. */
export function configureShortcuts(next: ShortcutConfig) {
  if (next.keymap === shortcutConfig.keymap && next.enabled === shortcutConfig.enabled) return;
  shortcutConfig = next;
  configListeners.forEach((listener) => listener());
}

export function useShortcutConfig(): ShortcutConfig {
  return useSyncExternalStore(
    (listener) => {
      configListeners.add(listener);
      return () => configListeners.delete(listener);
    },
    () => shortcutConfig,
  );
}

const SEQUENCE_TIMEOUT = 1500;

/**
 * O despacho dos atalhos, puro o bastante para testar: recebe a tecla e o estado da sequência e
 * devolve o que fazer. A fase de captura só olha acordes com modificador (chegam antes do Monaco
 * e do xterm); teclas soltas e sequências esperam a fase de bolha, para os controles da página
 * terem a vez.
 */
export function createDispatcher(getConfig: () => ShortcutConfig) {
  let pending: Chord[] = [];
  let since = 0;
  let cache: { version: number; keymap: Keymap; bindings: Binding[] } | null = null;

  const bindings = () => {
    const { keymap } = getConfig();
    if (!cache || cache.version !== version || cache.keymap !== keymap) {
      cache = { version, keymap, bindings: bindingsFor(actionCatalog(), keymap) };
    }
    return cache.bindings;
  };

  const tryRun = (candidates: Binding[], ctx: ActionContext, kind: TargetKind | null, modal: boolean) => {
    const { enabled } = getConfig();
    for (const binding of candidates) {
      const def = catalog.get(binding.action);
      const handler = handlerOf(binding.action);
      if (!def || !handler) continue;
      if (!enabled && !def.always) continue;
      if (kind && !def.allowIn?.includes(kind)) continue;
      if (modal && !def.inDialog) continue;
      if (handler.enabled && !handler.enabled(ctx)) continue;
      if (handler.run(ctx) === false) continue;
      return true;
    }
    return false;
  };

  return (event: KeyboardEvent, phase: "capture" | "bubble") => {
    const chord = chordOf(event);
    if (!chord || event.isComposing) return;
    const modified = isModified(chord);
    if ((phase === "capture") !== modified) return;
    if (phase === "bubble" && event.defaultPrevented) return;
    const target = event.target instanceof Element ? event.target : null;
    // Gravando um atalho em Configurações → Atalhos: a tecla é do gravador.
    if (target?.closest("[data-keys-recorder]")) return;
    const kind = targetKind(event.target);
    const modal = !!document.querySelector(MODAL);
    if (!modified && document.querySelector(POPUP)) return;
    const ctx = actionContext({ event, scopes: scopesFrom(target, route.pathname) });
    const all = bindings();

    const now = event.timeStamp || Date.now();
    const prefix = !modified && pending.length > 0 && now - since <= SEQUENCE_TIMEOUT ? pending : [];
    pending = [];
    for (const sequence of prefix.length ? [[...prefix, chord], [chord]] : [[chord]]) {
      const match = matchBindings(all, sequence, ctx.scopes);
      if (tryRun(match.exact, ctx, kind, modal)) {
        event.preventDefault();
        if (phase === "capture") event.stopPropagation();
        return;
      }
      if (match.prefix && !modified && !kind && !modal) {
        pending = sequence;
        since = now;
        return;
      }
    }
  };
}

/** Liga o despacho dos atalhos na janela enquanto o shell está montado. */
export function useShortcutDispatcher() {
  useEffect(() => {
    const dispatch = createDispatcher(() => shortcutConfig);
    const capture = (event: KeyboardEvent) => dispatch(event, "capture");
    const bubble = (event: KeyboardEvent) => dispatch(event, "bubble");
    window.addEventListener("keydown", capture, true);
    window.addEventListener("keydown", bubble);
    return () => {
      window.removeEventListener("keydown", capture, true);
      window.removeEventListener("keydown", bubble);
    };
  }, []);
}
