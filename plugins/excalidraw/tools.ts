import { text, toolError, type Config, type Tool, type ToolContext, type ToolResult } from "./av-plugin-sdk.ts";
import type { BoardStore } from "./store.ts";

export const BOARD_UI_URI = "ui://excalidraw/board.html";

const ELEMENT_SCHEMA = {
  type: "object",
  properties: {
    id: { type: "string" },
    type: { type: "string", enum: ["rectangle", "ellipse", "diamond", "text", "arrow", "line", "freedraw"] },
    x: { type: "number" },
    y: { type: "number" },
    width: { type: "number" },
    height: { type: "number" },
    text: { type: "string", description: "O texto, ou o rótulo no meio de uma forma ou seta." },
    fontSize: { type: "number" },
    strokeColor: { type: "string" },
    backgroundColor: { type: "string" },
    points: { type: "array", items: { type: "array", items: { type: "number" } } },
  },
  required: ["type", "x", "y"],
};

export function catalog(): Tool[] {
  return [
    {
      name: "list_boards",
      description: "Lista os quadros Excalidraw salvos (com id, título, contagem de elementos e data).",
      annotations: { readOnlyHint: true },
      inputSchema: { type: "object", properties: {} },
    },
    {
      name: "get_board",
      description: "Lê os metadados e os elementos de um quadro Excalidraw pelo id.",
      annotations: { readOnlyHint: true },
      _meta: { ui: { resourceUri: BOARD_UI_URI } },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string", description: "ID do quadro." } },
        required: ["id"],
      },
    },
    {
      name: "create_board",
      description: "Cria um novo quadro Excalidraw (opcionalmente já com elementos iniciais: retângulos, elipses, losangos, textos, setas e linhas).",
      annotations: { readOnlyHint: false },
      _meta: { ui: { resourceUri: BOARD_UI_URI } },
      inputSchema: {
        type: "object",
        properties: {
          title: { type: "string", description: "Título do quadro." },
          elements: { type: "array", items: ELEMENT_SCHEMA, description: "Elementos iniciais do diagrama." },
        },
        required: ["title"],
      },
    },
    {
      name: "update_board",
      description: "Adiciona, atualiza ou remove elementos de um quadro Excalidraw existente.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { resourceUri: BOARD_UI_URI } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string", description: "ID do quadro." },
          add: { type: "array", items: ELEMENT_SCHEMA, description: "Novos elementos a adicionar." },
          update: { type: "array", items: { type: "object", properties: { id: { type: "string" } }, required: ["id"] }, description: "Alterações parciais por id de elemento." },
          remove: { type: "array", items: { type: "string" }, description: "IDs dos elementos a remover." },
        },
        required: ["id"],
      },
    },
    {
      name: "delete_board",
      description: "Apaga um quadro Excalidraw pelo id.",
      annotations: { readOnlyHint: false },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" } },
        required: ["id"],
      },
    },
    {
      name: "get_board_image",
      description:
        "Devolve o snapshot PNG mais recente do quadro renderizado no app para você enxergar visualmente o diagrama e corrigir sobreposições ou alinhamentos.",
      annotations: { readOnlyHint: true },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string", description: "ID do quadro." } },
        required: ["id"],
      },
    },
    // Ferramentas exclusivas da UI MCP App (ocultas do catálogo dos agents)
    {
      name: "save_snapshot",
      description: "Salva o snapshot PNG renderizado pelo editor visual.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" }, png_base64: { type: "string" } },
        required: ["id", "png_base64"],
      },
    },
    {
      name: "load_scene",
      description: "Carrega a cena completa (.excalidraw) de um quadro para o editor visual.",
      annotations: { readOnlyHint: true },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
    },
    {
      name: "save_scene",
      description: "Salva a cena completa (.excalidraw) enviada pelo editor visual.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string" },
          title: { type: "string" },
          scene: { type: "object" },
          base: { type: "string", description: "O `updated_at` da cena que o editor tinha aberta." },
        },
        required: ["id", "scene"],
      },
    },
    {
      name: "rename_board",
      description: "Renomeia um quadro Excalidraw a partir do editor visual.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" }, title: { type: "string" } },
        required: ["id", "title"],
      },
    },
  ];
}

export function invoke(
  store: BoardStore,
  config: Config,
  name: string,
  args: Record<string, unknown>,
  context: ToolContext,
): ToolResult {
  const defaultRoughness = config.default_roughness === "0" ? 0 : 1;
  const projectId = typeof context.project_id === "string" ? context.project_id : null;
  try {
    switch (name) {
      case "list_boards":
        return text(JSON.stringify({ boards: store.list(projectId) }));
      case "get_board": {
        const id = String(args.id ?? "");
        const found = store.get(id);
        if (!found) return toolError(`Quadro não encontrado: ${id}`);
        const scene = { ...found.scene, elements: found.scene.elements.filter((e) => !e.isDeleted) };
        return text(JSON.stringify({ meta: found.meta, scene, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "create_board": {
        const title = String(args.title ?? "Quadro sem título");
        const elements = Array.isArray(args.elements) ? (args.elements as Record<string, unknown>[]) : [];
        const created = store.create(title, elements, projectId, defaultRoughness);
        return text(JSON.stringify({ meta: created.meta, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "update_board": {
        const id = String(args.id ?? "");
        const updated = store.updateElements(
          id,
          {
            add: Array.isArray(args.add) ? (args.add as Record<string, unknown>[]) : undefined,
            update: Array.isArray(args.update) ? (args.update as Record<string, unknown>[]) : undefined,
            remove: Array.isArray(args.remove) ? (args.remove as string[]) : undefined,
          },
          defaultRoughness,
        );
        return text(JSON.stringify({ meta: updated.meta, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "delete_board": {
        const id = String(args.id ?? "");
        const ok = store.delete(id);
        if (!ok) return toolError(`Quadro não encontrado: ${id}`);
        return text(JSON.stringify({ deleted: id }));
      }
      case "get_board_image": {
        const id = String(args.id ?? "");
        if (!store.get(id)) return toolError(`Quadro não encontrado: ${id}`);
        const base64 = store.getSnapshot(id);
        if (!base64) {
          return toolError("Ainda não há snapshot PNG deste quadro. Ele é gerado automaticamente assim que o quadro abre no app.");
        }
        return { content: [{ type: "image", data: base64, mimeType: "image/png" }] };
      }
      case "save_snapshot": {
        const id = String(args.id ?? "");
        const png = String(args.png_base64 ?? "");
        const bytes = store.saveSnapshot(id, png);
        return text(JSON.stringify({ saved: true, bytes }));
      }
      case "load_scene": {
        const id = String(args.id ?? "");
        const found = store.get(id);
        if (!found) return toolError(`Quadro não encontrado: ${id}`);
        return text(JSON.stringify(found));
      }
      case "save_scene": {
        const id = String(args.id ?? "");
        const scene = (args.scene && typeof args.scene === "object" ? args.scene : {}) as Record<string, unknown>;
        const title = typeof args.title === "string" ? args.title : undefined;
        const saved = store.saveScene(id, scene, title, typeof args.base === "string" ? args.base : undefined);
        return text(JSON.stringify({ meta: saved.meta, merged: saved.merged }));
      }
      case "rename_board": {
        const id = String(args.id ?? "");
        const title = String(args.title ?? "");
        return text(JSON.stringify({ meta: store.rename(id, title) }));
      }
      default:
        return toolError(`Ferramenta desconhecida: ${name}`);
    }
  } catch (error) {
    return toolError(error instanceof Error ? error.message : String(error));
  }
}
