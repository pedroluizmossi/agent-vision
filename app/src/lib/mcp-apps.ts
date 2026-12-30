import { createContext, useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import type { Task, ToolsReport } from "@/api";
import { useProjects } from "./daemon/projects";
import { projectOf } from "./projects";

/** Uma chamada de ferramenta concluída que tem uma interface (`ui://`) para mostrar na conversa. */
export interface InlineMcpApp {
  kind: "plugin" | "connection";
  sourceId: string;
  uri: string;
  /** A mesma interface do mesmo item (`meta.id`): só a última chamada da conversa a mostra. Sem item, cada chamada é a sua. */
  dedupeKey: string;
  title?: string;
  toolResult: Record<string, unknown>;
}

const VALID_URI = /^ui:\/\/(?!.*\.\.)\S+$/;
const SERVER = /^(?:mcp__agent[_-]vision__|agent[_-]vision[./])/;
// O id de um plugin ou o nome de uma conexão, que nunca tem `__`.
const SOURCE = /^[a-z0-9][a-z0-9_-]{0,31}$/;

/**
 * O nome da ferramenta no MCP do daemon (`<fonte>__<ferramenta>`), sem o que cada CLI põe na frente: `mcp__agent_vision__…` no
 * Claude Code, `agent_vision.…` no Codex e no Antigravity, e `av_call`, com o nome nos argumentos, no Oh My Pi.
 */
export function daemonTool(name: string, input?: unknown): string {
  if (name === "av_call") {
    const called = input && typeof input === "object" ? (input as Record<string, unknown>).name : undefined;
    return typeof called === "string" ? called : name;
  }
  return name.replace(SERVER, "");
}

/** A fonte de uma ferramenta de plugin ou de conexão. `null`: é do daemon ou da própria CLI. */
export function toolSource(name: string, input?: unknown): string | null {
  const full = daemonTool(name, input);
  const at = full.indexOf("__");
  const source = full.slice(0, Math.max(at, 0));
  return source !== "mcp" && SOURCE.test(source) && full.length > at + 2 ? source : null;
}

function record(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : undefined;
}

function word(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value.trim() : undefined;
}

/** O item de que o resultado fala: o id e o título em `meta`. */
function itemOf(text: string): { id?: string; title?: string; uri?: string; cut: boolean } {
  if (!text.trimStart().startsWith("{")) return { cut: false };
  try {
    const data = record(JSON.parse(text));
    const meta = record(data?.meta);
    return { id: word(meta?.id), title: word(meta?.title), uri: word(record(record(data?._meta)?.ui)?.resourceUri), cut: false };
  } catch {
    // A conversa guarda só o começo de um resultado grande.
    const id = text.match(/"meta"\s*:\s*\{\s*"id"\s*:\s*"([\w-]{1,64})"/)?.[1];
    return { id, title: id && text.match(/"title"\s*:\s*"([^"\\]{1,120})"/)?.[1], cut: true };
  }
}

/** O que a interface recebe de um resultado. De um cortado, que não é mais um JSON, só de que item ele fala. */
function shownResult(text: string, item: ReturnType<typeof itemOf>): Record<string, unknown> {
  const shown = item.cut && item.id ? JSON.stringify({ meta: { id: item.id, title: item.title } }) : text;
  return { content: [{ type: "text", text: shown }] };
}

/**
 * A interface de uma chamada concluída. Vale o que o catálogo da tarefa diz (`tools`); sem ele, o endereço que o resultado de um
 * plugin traz em `_meta.ui.resourceUri`.
 */
export function inlineMcpAppOf(name: string, input: unknown, content: unknown, tools?: ToolsReport["tools"], callId = ""): InlineMcpApp | null {
  const source = toolSource(name, input);
  if (!source) return null;
  const full = daemonTool(name, input);
  const listed = tools?.find((t) => t.name === full);
  const text = typeof content === "string" ? content : "";
  const item = itemOf(text);
  const uri = listed?.ui_uri ?? item.uri;
  if (!uri || !VALID_URI.test(uri)) return null;
  const from = listed?.source.match(/^(plugin|mcp):(.+)$/);
  if (listed && !from) return null;
  const kind = from?.[1] === "mcp" ? "connection" : "plugin";
  const sourceId = from?.[2] ?? source;
  return {
    kind, sourceId, uri, title: item.title,
    dedupeKey: [kind, sourceId, uri, item.id ? `item:${item.id}` : `call:${callId}`].join(":"),
    toolResult: shownResult(text, item),
  };
}

/** O item de que um resultado entregue a uma interface fala. */
export function resultItem(result: Record<string, unknown> | undefined): string | undefined {
  const first = record(Array.isArray(result?.content) ? result.content[0] : undefined);
  return typeof first?.text === "string" ? itemOf(first.text).id : undefined;
}

// ---------------- Resultados ao vivo (WebSocket → interfaces abertas) ----------------

type Kind = InlineMcpApp["kind"];
interface Listener {
  /** O painel da fonte, que mostra qualquer item. Sem isso, é o cartão de um item na conversa. */
  panel: boolean;
  /** A tarefa, a interface e o item do cartão. Sem a tarefa ou sem o item, ele não recebe nada ao vivo. */
  taskId?: string;
  uri?: string;
  item?: string;
  /** `from`: a tarefa da ferramenta que acabou de terminar. Sem ela, foi o usuário quem abriu o item. */
  deliver: (toolResult: Record<string, unknown>, from?: string) => void;
}
const listeners = new Map<string, Set<Listener>>();

function listenersOf(kind: Kind, sourceId: string): Listener[] {
  return [...listeners.get(`${kind}:${sourceId}`) ?? []];
}

export function subscribeMcpAppUpdates(kind: Kind, sourceId: string, listener: Listener): () => void {
  const key = `${kind}:${sourceId}`;
  const set = listeners.get(key) ?? new Set();
  listeners.set(key, set.add(listener));
  return () => {
    set.delete(listener);
    if (!set.size && listeners.get(key) === set) listeners.delete(key);
  };
}

/**
 * Uma ferramenta terminou bem na tarefa `taskId`: as interfaces abertas da mesma fonte se atualizam. Um cartão só ouve o próprio
 * item, na própria tarefa: duas conversas podem usar a mesma fonte. `tools`: o catálogo da tarefa, que diz a interface da ferramenta.
 */
export function publishMcpAppToolResult(taskId: string, name: string, input: unknown, content: unknown, tools?: ToolsReport["tools"]) {
  const source = toolSource(name, input);
  if (!source) return;
  if (!panels.has(source) && inlineMcpAppOf(name, input, content, tools)?.kind === "plugin") setUnseen(source, true);
  if (!listeners.size) return;
  const text = typeof content === "string" ? content : "";
  const item = itemOf(text);
  const result = shownResult(text, item);
  // Uma ferramenta sem interface própria também muda o item.
  const uri = inlineMcpAppOf(name, input, content, tools)?.uri;
  const own = (card: Listener) => card.taskId === taskId && !!card.item && card.item === item.id && (!uri || card.uri === uri);
  for (const kind of ["plugin", "connection"] as const) {
    for (const listener of listenersOf(kind, source)) {
      if (listener.panel || own(listener)) listener.deliver(result, taskId);
    }
  }
}

// ---------------- O cartão de uma interface na conversa ----------------

/** O que a conversa pede ao cartão montado antes de levá-lo para outro ponto: o iframe não sobrevive à mudança. */
export interface McpAppControl {
  /** O usuário está nele: em tela cheia, com o foco dentro ou com um pedido do app esperando resposta. */
  inUse: () => boolean;
  /** Avisa o app (`ui/resource-teardown`) e espera ele guardar o que falta, por pouco tempo. */
  teardown: () => Promise<void>;
}
export type McpAppControlRef = { current: McpAppControl | null };

// ---------------- O que o painel de cada plugin mostra ----------------

/**
 * O painel aberto de cada plugin e o item que está nele. Sem `item`, ele ainda não disse o que mostra.
 */
const panels = new Map<string, { item?: string }>();
/** Os plugins em que um agent mexeu com o painel fechado. */
const unseen = new Set<string>();
const panelListeners = new Set<() => void>();
const panelsChanged = () => panelListeners.forEach((listener) => listener());
const subscribePanels = (listener: () => void) => {
  panelListeners.add(listener);
  return () => void panelListeners.delete(listener);
};

function setUnseen(pluginId: string, on: boolean) {
  if (unseen.has(pluginId) === on) return;
  if (on) unseen.add(pluginId);
  else unseen.delete(pluginId);
  panelsChanged();
}

/** Diz que o painel do plugin está na tela. */
export function usePluginPanel(pluginId: string | undefined, item?: string) {
  useEffect(() => {
    if (!pluginId) return;
    const panel = { item };
    panels.set(pluginId, panel);
    unseen.delete(pluginId);
    panelsChanged();
    return () => {
      if (panels.get(pluginId) !== panel) return;
      panels.delete(pluginId);
      panelsChanged();
    };
  }, [pluginId, item]);
}

/** Onde o usuário vê o item: já no painel, no painel em outro item, ou com o painel fechado. */
export function useItemPlace(pluginId: string, item: string | undefined): "here" | "other" | "closed" {
  return useSyncExternalStore(subscribePanels, () => {
    const panel = panels.get(pluginId);
    if (!panel) return "closed";
    return !!item && panel.item === item ? "here" : "other";
  });
}

/** Um agent mexeu no plugin e o painel dele não estava aberto. */
export function usePluginUnseen(pluginId: string | undefined): boolean {
  return useSyncExternalStore(subscribePanels, () => !!pluginId && unseen.has(pluginId));
}

// ---------------- Abrir no painel lateral ----------------

type SidePanelListener = (pluginId: string) => void;
const sidePanelListeners = new Set<SidePanelListener>();
const pending = new Map<string, Record<string, unknown>>();

export function subscribePluginWindowOpen(listener: SidePanelListener): () => void {
  sidePanelListeners.add(listener);
  return () => {
    sidePanelListeners.delete(listener);
  };
}

/** Abre a janela do plugin no item do cartão. Fechada, ela o recebe quando montar. */
export function openMcpAppInSidePanel(pluginId: string, toolResult?: Record<string, unknown>) {
  if (toolResult) {
    // A marca diz à interface que foi o usuário quem pediu este item: sem ela, um painel já aberto em outro item não troca.
    const opened = { ...toolResult, _meta: { ...record(toolResult._meta), "agent-vision/open": true } };
    const panels = listenersOf("plugin", pluginId).filter((listener) => listener.panel);
    if (panels.length) panels.forEach((panel) => panel.deliver(opened));
    else pending.set(pluginId, opened);
  }
  for (const listener of sidePanelListeners) listener(pluginId);
}

export function consumePendingSidePanelPayload(pluginId: string): Record<string, unknown> | undefined {
  const payload = pending.get(pluginId);
  pending.delete(pluginId);
  return payload;
}

// ---------------- Rascunho ativo da conversa (para ui/message) ----------------

export interface ActiveCompose {
  insert: (text: string) => void;
  /** A conversa do rascunho. */
  taskId?: string;
}

const fileTargets = new Map<string, (files: File[]) => void>();

/** O campo da conversa passa a receber arquivos de fora dele. */
export function registerComposeFiles(taskId: string, attach: (files: File[]) => void): () => void {
  fileTargets.set(taskId, attach);
  return () => {
    if (fileTargets.get(taskId) === attach) fileTargets.delete(taskId);
  };
}

/** Anexa ao rascunho de uma conversa. `false`: o campo dela não está aberto. */
export function attachToCompose(compose: ActiveCompose, files: File[]): boolean {
  const attach = compose.taskId ? fileTargets.get(compose.taskId) : undefined;
  attach?.(files);
  return !!attach;
}

const composeStack: ActiveCompose[] = [];

export function registerActiveCompose(target: ActiveCompose): () => void {
  composeStack.push(target);
  return () => {
    const idx = composeStack.lastIndexOf(target);
    if (idx !== -1) composeStack.splice(idx, 1);
  };
}

/** O rascunho para o painel lateral, que não é de conversa nenhuma: o da última conversa aberta. */
export function getActiveCompose(): ActiveCompose | null {
  return composeStack.at(-1) ?? null;
}

/** A conversa em que os cartões estão: o projeto das chamadas deles e o rascunho, que é sempre o dela. */
export interface McpAppConversationValue {
  projectId?: string;
  /** `null`: a conversa está encerrada e não tem campo. */
  compose: ActiveCompose | null;
}
export const McpAppConversation = createContext<McpAppConversationValue | null>(null);

/** O valor de [`McpAppConversation`], que só muda com o projeto ou quando o campo entra ou sai: vai a todas as mensagens. */
export function useMcpAppConversation(task: Task, insert: ((text: string) => void) | null): McpAppConversationValue {
  const projectId = projectOf(task.origin_dir ?? task.cwd, useProjects().data ?? [])?.id;
  const latest = useRef(insert);
  latest.current = insert;
  const open = !!insert;
  const compose = useMemo<ActiveCompose | null>(() => (open ? { taskId: task.id, insert: (text) => latest.current?.(text) } : null), [open, task.id]);
  useEffect(() => (compose ? registerActiveCompose(compose) : undefined), [compose]);
  return useMemo(() => ({ projectId, compose }), [projectId, compose]);
}
