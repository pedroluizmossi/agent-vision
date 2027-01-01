import type { ActionTarget } from "./action-target";
import i18n from "@/lib/i18n";
import { useEffect, useRef, useSyncExternalStore, type RefObject } from "react";
import type { LucideIcon } from "lucide-react";
import {
  GLOBAL_SCOPE,
  bindingsFor,
  chordOf,
  isModified,
  keysOf,
  matchBindings,
  wheelChordOf,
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
export type ActionCategory = "go" | "view" | "tasks" | "help" | "board" | "window" | "services" | "terminal";

/** Onde o foco está quando a tecla chega: campo de texto, editor (Monaco) ou terminal (xterm). */
export type TargetKind = "input" | "editor" | "terminal";

export type ActionSurface = "command" | "button" | "menu" | "palette" | "shortcut";

export interface ActionContext {
  surface: ActionSurface;
  pathname: string;
  params: Record<string, string>;
  /** Do foco para fora, terminando em `global`. */
  scopes: Scope[];
  navigate: (to: string, search?: Record<string, string>) => void;
  /** A tecla que disparou, quando veio do teclado. */
  event?: KeyboardEvent;
  /** O giro que disparou, quando veio da rodinha. */
  wheel?: WheelEvent;
  payload?: unknown;
}

/** `false` diz que a ação não se aplica agora: a tecla segue para o próximo candidato (ou para a página). */
export type ActionHandler = (ctx: ActionContext) => void | boolean;

/** Chave i18n, ou chave e valores para interpolar. */
export type ActionText = string | [key: string, values: Record<string, unknown>];

const translate = (text: ActionText | undefined) =>
  text === undefined ? undefined : typeof text === "string" ? i18n.t(text) : i18n.t(text[0], text[1]);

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
  input?: (ctx: ActionContext) => unknown;
  keywords?: string[];
  /** Atalhos padrão; o usuário muda em Configurações → Atalhos. */
  keys?: string[];
  /** Aceita a rodinha do mouse com um modificador. Quem trata liga `useWheelShortcuts` na área em que ela vale. */
  wheel?: boolean;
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
  pluginMenu?: "task" | "project" | "session" | "file";
  menu?: { kind: ActionTarget["kind"]; group: number; order: number; title?: string };
  /** Nome que depende do alvo (encerrar ou reabrir, por exemplo); chave i18n ou, com `label`, texto. */
  titleFor?: (ctx: ActionContext) => string | undefined;
  /** Nome pronto que depende do alvo, sem tradução: o que um plugin declara. Vale no lugar do `titleFor`. */
  labelFor?: (ctx: ActionContext) => string | undefined;
  destructive?: boolean;
  /** O que um agent confirma antes de executar: chave i18n, ou chave e valores. */
  confirm?: (ctx: ActionContext) => ActionText | undefined;
  visible?: (ctx: ActionContext) => boolean;
  // Um alvo explícito pode ter executor próprio mesmo com a janela de atalhos fechada.
  forTarget?: (payload: unknown) => { run: ActionHandler; enabled?: (ctx: ActionContext) => boolean } | undefined;
  run?: ActionHandler;
  enabled?: (ctx: ActionContext) => boolean;
}

const catalog = new Map<string, ActionDef>();
type Handler = { run: ActionHandler; enabled?: (ctx: ActionContext) => boolean; visible?: (ctx: ActionContext) => boolean; mine?: (ctx: ActionContext) => boolean };
const handlers = new Map<string, Handler[]>();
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

/**
 * O estado de quem trata mudou (uma mutação começou ou terminou): botões e menus abertos releem
 * `enabled`/`visible`.
 */
export function invalidateActions() {
  changed();
}

/** Acrescenta (ou substitui, pelo id) definições ao catálogo. */
export function defineActions(defs: readonly ActionDef[]) {
  for (const def of defs) catalog.set(def.id, def);
  changed();
}

/** Uma atualização de permissões troca todas as contribuições do host de uma vez. */
export function registerPluginActions(actions: ActionDef[]) {
  const added = actions.filter((def) => def.id.startsWith("plugin.") && !catalog.has(def.id));
  if (!added.length) return () => {};
  defineActions(added);
  return () => {
    for (const def of added) {
      if (catalog.get(def.id) === def) catalog.delete(def.id);
    }
    changed();
  };
}

export function actionCatalog(): ActionDef[] {
  return [...catalog.values()].filter((def) => !def.contextual);
}

export function getAction(id: string): ActionDef | undefined {
  return catalog.get(id);
}

/** O catálogo, atualizado quando algo é definido ou alguém passa a tratar uma ação. */
export function useActionCatalog(includeContextual = false): ActionDef[] {
  useSyncExternalStore(subscribe, () => version);
  return includeContextual ? [...catalog.values()] : actionCatalog();
}

export function useResolvedAction(id: string, target: ActionTarget, surface: "button" | "menu") {
  useSyncExternalStore(subscribe, () => version);
  return resolveAction(id, target, surface);
}

/**
 * Trata a ação enquanto o componente está montado. O último a montar tem a vez (o editor em foco
 * pode assumir `editor.save`, por exemplo), a não ser que outro diga em `mine` que é a dele: a conversa do lado que
 * tem o foco, com a tela dividida.
 */
export function useActionHandler(id: string | null, run: ActionHandler, enabled?: (ctx: ActionContext) => boolean,
  visible?: (ctx: ActionContext) => boolean, mine?: (ctx: ActionContext) => boolean) {
  const latest = useRef({ run, enabled, visible, mine });
  latest.current = { run, enabled, visible, mine };
  const hasEnabled = !!enabled;
  const hasVisible = !!visible;
  useEffect(() => {
    if (!id) return;
    const entry: Handler = {
      run: (ctx: ActionContext) => latest.current.run(ctx),
      enabled: hasEnabled ? (ctx: ActionContext) => latest.current.enabled?.(ctx) ?? true : undefined,
      visible: hasVisible ? (ctx: ActionContext) => latest.current.visible?.(ctx) ?? true : undefined,
      mine: (ctx: ActionContext) => latest.current.mine?.(ctx) ?? false,
    };
    const stack = handlers.get(id) ?? [];
    handlers.set(id, [...stack, entry]);
    changed();
    return () => {
      const rest = (handlers.get(id) ?? []).filter((e) => e !== entry);
      if (rest.length) handlers.set(id, rest);
      else handlers.delete(id);
      changed();
    };
  }, [id, hasEnabled, hasVisible]);
}

export function useDialogAction(id: string | null, open: (payload: unknown) => void, enabled?: () => boolean) {
  useActionHandler(id, ({ payload }) => open(payload), enabled);
}

type RouteSource = Pick<ActionContext, "pathname" | "params" | "navigate">;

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
  return { ...route, surface: "command", scopes: scopesFrom(focused, route.pathname), ...extra };
}

/** A definição e o componente montado podem restringir a ação. Nenhum libera o outro. */
function evaluate(def: ActionDef, ctx: ActionContext) {
  if (ctx.surface === "palette" && def.palette === false) return;
  if (def.contextual && ctx.payload == null) return;
  if (def.visible && !def.visible(ctx)) return;
  const stack = handlers.get(def.id);
  const handler: Handler | undefined = def.forTarget?.(ctx.payload) ?? stack?.findLast((entry) => entry.mine?.(ctx)) ?? stack?.at(-1);
  // Quem trata também pode esconder: só ele sabe, por exemplo, se há com o que comparar.
  if (handler?.visible && !handler.visible(ctx)) return;
  const run = handler?.run ?? def.run;
  const disabled = !run || def.enabled?.(ctx) === false || handler?.enabled?.(ctx) === false;
  return { disabled, confirm: translate(def.confirm?.(ctx)), title: def.titleFor?.(ctx), label: def.labelFor?.(ctx) ?? def.label, run };
}

export function resolveAction(id: string, payload?: unknown, surface: ActionSurface = "command") {
  const def = catalog.get(id);
  if (!def) return;
  const state = evaluate(def, actionContext({ payload, surface }));
  if (!state) return;
  return { id, def: state.label === def.label ? def : { ...def, label: state.label }, disabled: state.disabled, confirm: state.confirm, destructive: def.destructive,
    title: state.title ?? def.menu?.title ?? def.title, run: () => runAction(id, payload, surface) };
}

export function resolveTargetMenu(target: ActionTarget) {
  return [...catalog.values()].flatMap(({ id, menu }) => {
    if (!menu || menu.kind !== target.kind) return [];
    const state = resolveAction(id, target, "menu");
    return state ? [{ ...state, group: menu.group, order: menu.order }] : [];
  }).sort((a, b) => a.group - b.group || a.order - b.order);
}

/** O menu do alvo, atualizado quando quem trata muda de estado (uma mutação termina, por exemplo). */
export function useTargetMenu(target: ActionTarget) {
  useSyncExternalStore(subscribe, () => version);
  return resolveTargetMenu(target);
}

function dispatch(id: string, ctx: ActionContext): boolean {
  const def = catalog.get(id);
  const state = def && evaluate(def, ctx);
  if (!state?.run || state.disabled) return false;
  return state.run(def?.input ? { ...ctx, payload: def.input(ctx) } : ctx) !== false;
}

export function runAction(id: string, payload?: unknown, surface: ActionSurface = "command"): boolean {
  return dispatch(id, actionContext({ payload, surface }));
}

export function isActionEnabled(id: string, payload?: unknown, surface: ActionSurface = "command"): boolean {
  return resolveAction(id, payload, surface)?.disabled === false;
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
      if (!def) continue;
      if (!enabled && !def.always) continue;
      if (kind && !def.allowIn?.includes(kind)) continue;
      if (modal && !def.inDialog) continue;
      if (dispatch(binding.action, ctx)) return true;
    }
    return false;
  };

  return (event: KeyboardEvent | WheelEvent, phase: "capture" | "bubble") => {
    const chord = event instanceof WheelEvent ? wheelChordOf(event) : chordOf(event);
    if (!chord || ("isComposing" in event && event.isComposing)) return;
    const modified = isModified(chord);
    if ((phase === "capture") !== modified) return;
    if (phase === "bubble" && event.defaultPrevented) return;
    const target = event.target instanceof Element ? event.target : null;
    // Gravando um atalho em Configurações → Atalhos: a tecla é do gravador.
    if (target?.closest("[data-keys-recorder]")) return;
    const kind = targetKind(event.target);
    const all = bindings();
    // Em campos de texto, só procure menus e diálogos na página se algum atalho puder agir.
    if (kind && !pending.length && !all.some((binding) =>
      binding.sequence.length === 1 && binding.sequence[0] === chord && catalog.get(binding.action)?.allowIn?.includes(kind)
    )) return;
    const modal = !!document.querySelector(MODAL);
    if (!modified && document.querySelector(POPUP)) return;
    const ctx = actionContext({ surface: "shortcut", ...(event instanceof WheelEvent ? { wheel: event } : { event }), scopes: scopesFrom(target, route.pathname) });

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

/** Quanto rolar por passo, em pixels: menos que um dente da rodinha, e o bastante para a pinça do touchpad não disparar. */
const NOTCH = 50;

/**
 * Os atalhos com a rodinha dentro de `box`. Fica na área, e não na janela: um ouvinte que pode impedir a rolagem deixaria
 * o app todo mais lento para rolar. Com `scope`, só as ações dele contam; `on` desliga.
 */
export function useWheelShortcuts(box: RefObject<HTMLElement | null>, { scope, on = true }: { scope?: Scope; on?: boolean } = {}) {
  useEffect(() => {
    const el = box.current;
    if (!el || !on) return;
    const dispatch = createDispatcher(() => shortcutConfig);
    let rolled = 0;
    const listen = (event: WheelEvent) => {
      // Num diagrama interativo, a rodinha é o zoom dele.
      if (event.target instanceof Element && event.target.closest(".react-flow")) return;
      const chord = wheelChordOf(event);
      const { keymap, enabled } = shortcutConfig;
      if (!chord || !enabled || !actionCatalog().some((def) => def.wheel && (!scope || def.scope === scope) && keysOf(def, keymap).includes(chord))) return;
      // Também nos passos pequenos: senão o navegador amplia a página inteira, e o editor rola.
      event.preventDefault();
      event.stopPropagation();
      const delta = event.deltaY || event.deltaX;
      if (Math.sign(delta) !== Math.sign(rolled)) rolled = 0;
      rolled += event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? delta : Math.sign(delta) * NOTCH;
      if (Math.abs(rolled) < NOTCH) return;
      rolled = 0;
      dispatch(event, "capture");
    };
    // Na descida e sem `passive`: o Monaco trata a rodinha antes de ela subir.
    el.addEventListener("wheel", listen, { passive: false, capture: true });
    return () => el.removeEventListener("wheel", listen, { capture: true });
  }, [box, scope, on]);
}
