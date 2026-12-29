import type { ToolsReport } from "@/api";

/** Uma chamada de ferramenta concluída que tem uma interface (`ui://`) para mostrar na conversa. */
export interface InlineMcpApp {
  kind: "plugin" | "connection";
  sourceId: string;
  uri: string;
  /** A mesma interface do mesmo item (`meta.id`): só a última chamada da conversa a mostra. */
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
function daemonTool(name: string, input?: unknown): string {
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

/**
 * A interface de uma chamada concluída. Vale o que o catálogo da tarefa diz (`tools`); sem ele, o endereço que o resultado de um
 * plugin traz em `_meta.ui.resourceUri`.
 */
export function inlineMcpAppOf(name: string, input: unknown, content: unknown, tools?: ToolsReport["tools"]): InlineMcpApp | null {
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
  // De um resultado cortado, a interface recebe só de que item ele fala.
  const shown = item.cut && item.id ? JSON.stringify({ meta: { id: item.id, title: item.title } }) : text;
  return {
    kind, sourceId, uri, title: item.title,
    dedupeKey: [kind, sourceId, uri, item.id ?? ""].join(":"),
    toolResult: { content: [{ type: "text", text: shown }] },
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
  /** O item do cartão. */
  item?: string;
  deliver: (toolResult: Record<string, unknown>) => void;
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

/** Uma ferramenta terminou bem: as interfaces abertas da mesma fonte se atualizam. Um cartão só ouve o próprio item. */
export function publishMcpAppToolResult(name: string, input: unknown, content: unknown) {
  const source = toolSource(name, input);
  if (!source || !listeners.size) return;
  const result = { content: [{ type: "text", text: typeof content === "string" ? content : "" }] };
  const item = resultItem(result);
  for (const kind of ["plugin", "connection"] as const) {
    for (const listener of listenersOf(kind, source)) {
      if (listener.panel || !listener.item || listener.item === item) listener.deliver(result);
    }
  }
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
    const panels = listenersOf("plugin", pluginId).filter((listener) => listener.panel);
    if (panels.length) panels.forEach((panel) => panel.deliver(toolResult));
    else pending.set(pluginId, toolResult);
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
}

const composeStack: ActiveCompose[] = [];

export function registerActiveCompose(target: ActiveCompose): () => void {
  composeStack.push(target);
  return () => {
    const idx = composeStack.lastIndexOf(target);
    if (idx !== -1) composeStack.splice(idx, 1);
  };
}

export function getActiveCompose(): ActiveCompose | null {
  return composeStack.at(-1) ?? null;
}
