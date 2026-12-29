import type { ToolsReport } from "@/api";

/**
 * Detecta se uma chamada de ferramenta concluída no transcript deve renderizar um MCP App inline,
 * seja de um plugin (`plugin:<id>`) ou de uma conexão MCP externa (`mcp:<nome>`).
 */
export interface InlineMcpApp {
  kind: "plugin" | "connection";
  sourceId: string;
  uri: string;
  /** Chave estável para deduplicar chamadas repetidas ao mesmo recurso/quadro na conversa. */
  dedupeKey: string;
  title?: string;
  toolResult: Record<string, unknown>;
}

const VALID_URI = /^ui:\/\/[^\s]+$/;

function stripMcpServerPrefix(name: string): string {
  if (name.startsWith("mcp__agent_vision__")) return name.slice("mcp__agent_vision__".length);
  if (name.startsWith("mcp__agent-vision__")) return name.slice("mcp__agent-vision__".length);
  return name;
}

export function extractPluginFromToolName(name: string): { pluginId: string; tool: string } | null {
  const stripped = stripMcpServerPrefix(name);
  const idx = stripped.indexOf("__");
  if (idx <= 0) return null;
  const pluginId = stripped.slice(0, idx);
  const tool = stripped.slice(idx + 2);
  if (!/^[a-z][a-z0-9-]{1,31}$/.test(pluginId) || !tool) return null;
  return { pluginId, tool };
}

function sourceFromCatalog(source: string): { kind: "plugin" | "connection"; sourceId: string } | null {
  if (source.startsWith("plugin:")) return { kind: "plugin", sourceId: source.slice("plugin:".length) };
  if (source.startsWith("mcp:")) return { kind: "connection", sourceId: source.slice("mcp:".length) };
  return null;
}

export function inlineMcpAppOf(
  toolName: string,
  content: unknown,
  taskTools?: ToolsReport["tools"],
): InlineMcpApp | null {
  const textContent = typeof content === "string" ? content : "";
  const strippedName = stripMcpServerPrefix(toolName);

  // 1. Consulta o catálogo da tarefa (suporta plugins E servidores MCP externos `mcp:<nome>`).
  if (taskTools?.length) {
    const entry = taskTools.find((t) => t.name === strippedName && t.ui_uri && VALID_URI.test(t.ui_uri) && !t.ui_uri.includes(".."));
    const src = entry ? sourceFromCatalog(entry.source) : null;
    if (entry?.ui_uri && src) {
      let title: string | undefined;
      let instanceId = "";
      let toolResult: Record<string, unknown> = { content: [{ type: "text", text: textContent }] };
      if (textContent.trim().startsWith("{")) {
        try {
          const parsed = JSON.parse(textContent) as Record<string, unknown>;
          const meta = parsed.meta as Record<string, unknown> | undefined;
          if (typeof meta?.id === "string" && meta.id.trim()) instanceId = meta.id.trim();
          if (typeof meta?.title === "string" && meta.title.trim()) title = meta.title.trim();
        } catch {
          // Saída truncada de Excalidraw antigo
          const idMatch = textContent.match(/"meta"\s*:\s*\{\s*"id"\s*:\s*"([a-zA-Z0-9_-]{1,64})"/);
          if (idMatch) {
            instanceId = idMatch[1];
            const titleMatch = textContent.match(/"title"\s*:\s*"([^"]{1,120})"/);
            title = titleMatch?.[1];
            const meta = { id: idMatch[1], ...(title ? { title } : {}) };
            toolResult = { content: [{ type: "text", text: JSON.stringify({ meta }) }] };
          }
        }
      }
      return {
        kind: src.kind,
        sourceId: src.sourceId,
        uri: entry.ui_uri,
        dedupeKey: `${src.kind}:${src.sourceId}:${entry.ui_uri}:${instanceId}`,
        title,
        toolResult,
      };
    }
  }

  // 2. Fallback por conteúdo JSON (funciona mesmo sem o catálogo da tarefa carregado).
  const parsedName = extractPluginFromToolName(toolName);
  if (!parsedName || !textContent.trim().startsWith("{")) return null;
  let data: Record<string, unknown> | null = null;
  try {
    const raw = JSON.parse(textContent);
    if (raw && typeof raw === "object" && !Array.isArray(raw)) {
      data = raw as Record<string, unknown>;
    }
  } catch {
    if (
      parsedName.pluginId === "excalidraw" &&
      (parsedName.tool === "create_board" || parsedName.tool === "update_board" || parsedName.tool === "get_board")
    ) {
      const idMatch = textContent.match(/"meta"\s*:\s*\{\s*"id"\s*:\s*"([a-zA-Z0-9_-]{1,64})"/);
      if (idMatch) {
        const titleMatch = textContent.match(/"title"\s*:\s*"([^"]{1,120})"/);
        const meta = { id: idMatch[1], ...(titleMatch ? { title: titleMatch[1] } : {}) };
        return {
          kind: "plugin",
          sourceId: "excalidraw",
          uri: "ui://excalidraw/board.html",
          dedupeKey: `plugin:excalidraw:ui://excalidraw/board.html:${idMatch[1]}`,
          title: titleMatch?.[1],
          toolResult: { content: [{ type: "text", text: JSON.stringify({ meta }) }] },
        };
      }
    }
    return null;
  }
  if (!data) return null;

  const meta = data._meta as Record<string, unknown> | undefined;
  const ui = meta?.ui as Record<string, unknown> | undefined;
  const explicitUri = typeof ui?.resourceUri === "string" ? ui.resourceUri : null;

  let uri: string | null = explicitUri && VALID_URI.test(explicitUri) && !explicitUri.includes("..") ? explicitUri : null;
  let title: string | undefined;

  const boardMeta = data.meta as Record<string, unknown> | undefined;
  const scene = data.scene as Record<string, unknown> | undefined;
  if (!uri && parsedName.pluginId === "excalidraw" && (scene?.type === "excalidraw" || typeof boardMeta?.id === "string")) {
    uri = "ui://excalidraw/board.html";
  }
  if (typeof boardMeta?.title === "string" && boardMeta.title.trim()) {
    title = boardMeta.title.trim();
  }

  const instanceId = typeof boardMeta?.id === "string" ? boardMeta.id : "";
  if (!uri) return null;
  return {
    kind: "plugin",
    sourceId: parsedName.pluginId,
    uri,
    dedupeKey: `plugin:${parsedName.pluginId}:${uri}:${instanceId}`,
    title,
    toolResult: { content: [{ type: "text", text: textContent }] },
  };
}

// ---------------- Push ao vivo (WebSocket → MCP Apps abertos) ----------------

type UpdateListener = (toolResult: Record<string, unknown>) => void;
const listeners = new Map<string, Set<UpdateListener>>();

function channelKey(kind: "plugin" | "connection", sourceId: string) {
  return `${kind}:${sourceId}`;
}

export function subscribeMcpAppUpdates(
  kind: "plugin" | "connection",
  sourceId: string,
  listener: UpdateListener,
): () => void {
  const key = channelKey(kind, sourceId);
  let set = listeners.get(key);
  if (!set) {
    set = new Set();
    listeners.set(key, set);
  }
  set.add(listener);
  return () => {
    set?.delete(listener);
    if (set && set.size === 0) listeners.delete(key);
  };
}

/**
 * Chamado pelo sincronizador de WebSocket quando um `tool_result` conclui com sucesso.
 * Notifica qualquer `<McpAppHost />` aberto daquela fonte para atualizar ao vivo.
 */
export function publishMcpAppToolResult(toolName: string, content: unknown) {
  const parsed = extractPluginFromToolName(toolName);
  if (!parsed) return;
  const textContent = typeof content === "string" ? content : "";
  const payload: Record<string, unknown> = { content: [{ type: "text", text: textContent }] };
  for (const kind of ["plugin", "connection"] as const) {
    const set = listeners.get(channelKey(kind, parsed.pluginId));
    if (!set) continue;
    for (const fn of set) fn(payload);
  }
}

// ---------------- Abrir no painel lateral do workbench ----------------

type SidePanelListener = (req: { pluginId: string; toolResult?: Record<string, unknown> }) => void;
const sidePanelListeners = new Set<SidePanelListener>();
const pendingSidePanelPayloads = new Map<string, Record<string, unknown>>();

export function subscribePluginWindowOpen(listener: SidePanelListener): () => void {
  sidePanelListeners.add(listener);
  return () => sidePanelListeners.delete(listener);
}

/**
 * Abre a janela lateral do plugin no workbench e foca o recurso/quadro atual (se já estiver aberto,
 * envia `ui/notifications/tool-result` imediatamente; se ainda vai montar, guarda o payload pendente).
 */
export function openMcpAppInSidePanel(pluginId: string, toolResult?: Record<string, unknown>) {
  if (toolResult) {
    pendingSidePanelPayloads.set(pluginId, toolResult);
    const set = listeners.get(channelKey("plugin", pluginId));
    if (set) {
      for (const fn of set) fn(toolResult);
    }
  }
  for (const fn of sidePanelListeners) fn({ pluginId, toolResult });
}

export function consumePendingSidePanelPayload(pluginId: string): Record<string, unknown> | undefined {
  const payload = pendingSidePanelPayloads.get(pluginId);
  if (payload) pendingSidePanelPayloads.delete(pluginId);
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
