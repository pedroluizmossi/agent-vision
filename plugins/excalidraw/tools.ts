import { text, toolError, type Config, type Tool, type ToolContext, type ToolResult } from "./av-plugin-sdk.ts";
import type { BoardStore } from "./store.ts";

export const BOARD_UI_URI = "ui://excalidraw/board.html";

/** O daemon recusa para o agent um resultado acima de 512 KiB, já escapado dentro da resposta. */
const MAX_AGENT_BYTES = 480 * 1024;

const ARROWHEADS = ["arrow", "triangle", "circle", "diamond", "bar", null];

/** O que se pode mudar num elemento que já existe. */
const FIELDS = {
  x: { type: "number" },
  y: { type: "number" },
  width: { type: "number" },
  height: { type: "number" },
  text: { type: "string", description: "O texto, ou o rótulo no meio de uma forma ou seta." },
  fontSize: { type: "number" },
  strokeColor: { type: "string" },
  backgroundColor: { type: "string" },
  fillStyle: { type: "string", enum: ["solid", "hachure", "cross-hatch", "zigzag"] },
  strokeStyle: { type: "string", enum: ["solid", "dashed", "dotted"] },
  strokeWidth: { type: "number", description: "1 (fino), 2 (padrão) ou 4 (grosso)." },
  opacity: { type: "number", minimum: 0, maximum: 100 },
  link: { type: ["string", "null"], description: "Um endereço https que abre ao clicar no elemento." },
  points: {
    type: "array",
    items: { type: "array", items: { type: "number" }, minItems: 2 },
    description: "Pontos relativos a `x` e `y`, como [[0, 0], [40, 20]]. Obrigatório em `freedraw`, com 2 ou mais.",
  },
  from: { type: ["string", "null"], description: "Só em `arrow`: o id da forma de onde ela sai. A seta fica presa e acompanha a forma. `null` solta." },
  to: { type: ["string", "null"], description: "Só em `arrow`: o id da forma aonde ela chega. Com `from` e `to`, não precisa de `x`, `y` nem `points`." },
  startArrowhead: { enum: ARROWHEADS },
  endArrowhead: { enum: ARROWHEADS },
  groupIds: { type: "array", items: { type: "string" }, description: "Elementos com o mesmo id de grupo são selecionados e movidos juntos no editor." },
  name: { type: "string", description: "Só em `frame`: o título da moldura." },
  children: {
    type: "array", items: { type: "string" },
    description: "Só em `frame`: a lista completa dos ids que ficam dentro. Sem `x`, `y`, `width` e `height`, a moldura se ajusta a eles.",
  },
};

const ELEMENT_SCHEMA = {
  type: "object",
  properties: {
    id: { type: "string", description: "Dê um id às formas que uma seta ou moldura da mesma chamada vai citar." },
    type: { type: "string", enum: ["rectangle", "ellipse", "diamond", "text", "arrow", "line", "freedraw", "frame"] },
    ...FIELDS,
  },
  required: ["type"],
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
      description: "Lê os metadados e os elementos de um quadro Excalidraw pelo id. As imagens coladas vêm só como elemento, sem o conteúdo.",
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
      description: "Cria um novo quadro Excalidraw (opcionalmente já com elementos iniciais: retângulos, elipses, losangos, textos, setas, linhas e molduras).",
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
      description: "Adiciona, atualiza ou remove elementos de um quadro Excalidraw existente. O rótulo e as setas presas acompanham a forma movida, e o que está numa moldura anda com ela. `ignored` lista os ids que não estão no quadro.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { resourceUri: BOARD_UI_URI } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string", description: "ID do quadro." },
          add: { type: "array", items: ELEMENT_SCHEMA, description: "Novos elementos a adicionar." },
          update: { type: "array", items: { type: "object", properties: { id: { type: "string" }, ...FIELDS }, required: ["id"] }, description: "Alterações parciais por id de elemento." },
          remove: { type: "array", items: { type: "string" }, description: "IDs dos elementos a remover." },
        },
        required: ["id"],
      },
    },
    {
      name: "add_image",
      description:
        "Põe uma imagem da pasta da tarefa num quadro (PNG, JPEG, GIF, WebP, AVIF ou SVG, até 4 MB). Sem `width` e `height`, vale o tamanho do arquivo, reduzido a 480 no lado maior. Devolve o elemento criado, que `update_board` move ou remove pelo id.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { resourceUri: BOARD_UI_URI, visibility: ["model"] } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string", description: "ID do quadro." },
          path: { type: "string", "x-av-image": true, description: "Caminho da imagem: relativo à pasta da tarefa, ou absoluto dentro dela." },
          x: { type: "number" },
          y: { type: "number" },
          width: { type: "number", exclusiveMinimum: 0 },
          height: { type: "number", exclusiveMinimum: 0 },
          frameId: { type: "string", description: "O id da moldura em que ela fica." },
        },
        required: ["id", "path", "x", "y"],
      },
    },
    {
      name: "duplicate_board",
      description: "Cria uma cópia de um quadro, com as imagens, para mudar sem mexer no original.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { resourceUri: BOARD_UI_URI } },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string", description: "ID do quadro." }, title: { type: "string", description: "Título da cópia." } },
        required: ["id"],
      },
    },
    {
      name: "rename_board",
      description: "Muda o título de um quadro.",
      annotations: { readOnlyHint: false },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" }, title: { type: "string" } },
        required: ["id", "title"],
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
        "Devolve o snapshot PNG mais recente do quadro renderizado no app para você enxergar visualmente o diagrama e corrigir sobreposições ou alinhamentos. A imagem só muda com o quadro aberto no app; se for de uma versão anterior, o resultado avisa.",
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
        properties: {
          id: { type: "string" },
          png_base64: { type: "string" },
          updated_at: { type: "string", description: "O `updated_at` da cena desenhada." },
        },
        required: ["id", "png_base64", "updated_at"],
      },
    },
    {
      name: "load_scene",
      description: "Carrega um pedaço da cena completa (.excalidraw) de um quadro para o editor visual, em base64.",
      annotations: { readOnlyHint: true },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: { type: "object", properties: { id: { type: "string" }, part: { type: "integer" } }, required: ["id"] },
    },
    {
      name: "save_file",
      description: "Salva um pedaço de uma imagem que a cena usa (`missing_files` do save_scene).",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string" },
          file_id: { type: "string" },
          mime_type: { type: "string" },
          created: { type: "number" },
          part: { type: "integer" },
          parts: { type: "integer" },
          data: { type: "string", description: "O pedaço do `dataURL`." },
        },
        required: ["id", "file_id", "mime_type", "part", "parts", "data"],
      },
    },
    {
      name: "save_scene_part",
      description: "Recebe um pedaço, em base64, de uma cena que não cabe numa chamada. Quem grava é save_scene, com o mesmo `upload`.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" }, upload: { type: "string" }, part: { type: "integer" }, data: { type: "string" } },
        required: ["id", "upload", "part", "data"],
      },
    },
    {
      name: "save_scene",
      description: "Salva a cena (.excalidraw) enviada pelo editor visual, inteira em `scene` ou já entregue por save_scene_part. As imagens vão por save_file.",
      annotations: { readOnlyHint: false },
      _meta: { ui: { visibility: ["app"] } },
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string" },
          title: { type: "string" },
          scene: { type: "object" },
          upload: { type: "string", description: "O envio de save_scene_part, no lugar de `scene`." },
          parts: { type: "integer", description: "Quantos pedaços o envio tem." },
          base: { type: "string", description: "O `updated_at` da cena que o editor tinha aberta." },
        },
        required: ["id"],
      },
    },
  ];
}

/** O quadro como um agent o lê: sem o apagado e sem as imagens em base64. Se ainda não couber, sem os pontos dos traços à mão. */
function boardForAgent(found: NonNullable<ReturnType<BoardStore["get"]>>): ToolResult {
  const { files: _files, ...scene } = found.scene;
  const elements = scene.elements.filter((e) => !e.isDeleted);
  const reply = (shown: unknown[]) => text(JSON.stringify({ meta: found.meta, scene: { ...scene, elements: shown }, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
  const fits = (result: ToolResult) => Buffer.byteLength(JSON.stringify(result)) <= MAX_AGENT_BYTES;
  const full = reply(elements);
  if (fits(full)) return full;
  const brief = reply(elements.map((e) => {
    if (e.type !== "freedraw") return e;
    const { points, pressures: _pressures, ...rest } = e;
    return { ...rest, points_omitted: points?.length ?? 0 };
  }));
  return fits(brief) ? brief : toolError(`O quadro tem ${elements.length} elementos e não cabe numa resposta. Use \`get_board_image\` para vê-lo.`);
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
        return boardForAgent(found);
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
        return text(JSON.stringify({ meta: updated.meta, ...(updated.ignored.length ? { ignored: updated.ignored } : {}), _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "add_image": {
        const id = String(args.id ?? "");
        const image = context.images?.path;
        if (!image) return toolError("A imagem não chegou: esta ferramenta só funciona pelo agent de uma tarefa.");
        const number = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? value : undefined);
        const size = (value: unknown) => { const n = number(value); return n !== undefined && n > 0 ? n : undefined; };
        const { meta, element } = store.addImage(id, { mimeType: image.mime_type, base64: image.data }, {
          x: number(args.x), y: number(args.y), width: size(args.width), height: size(args.height),
          frameId: typeof args.frameId === "string" ? args.frameId : undefined,
        });
        const { x, y, width, height } = element;
        return text(JSON.stringify({ meta, element: { id: element.id, x, y, width, height }, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "duplicate_board": {
        const copy = store.duplicate(String(args.id ?? ""), typeof args.title === "string" ? args.title : undefined);
        return text(JSON.stringify({ meta: copy, _meta: { ui: { resourceUri: BOARD_UI_URI } } }));
      }
      case "delete_board": {
        const id = String(args.id ?? "");
        const ok = store.delete(id);
        if (!ok) return toolError(`Quadro não encontrado: ${id}`);
        return text(JSON.stringify({ deleted: id }));
      }
      case "get_board_image": {
        const id = String(args.id ?? "");
        const meta = store.get(id)?.meta;
        if (!meta) return toolError(`Quadro não encontrado: ${id}`);
        if (!meta.element_count) return toolError("O quadro está vazio: não há imagem para mostrar.");
        const base64 = store.getSnapshot(id);
        if (!base64) {
          return toolError("Ainda não há snapshot PNG deste quadro. Ele é gerado automaticamente assim que o quadro abre no app.");
        }
        const image = { type: "image", data: base64, mimeType: "image/png" };
        if (meta.snapshot_at === meta.updated_at) return { content: [image] };
        const warning = "Atenção: esta imagem é de uma versão anterior do quadro e não mostra as últimas mudanças. Ela só é refeita com o quadro aberto no app; tente de novo em alguns segundos ou confira com `get_board`.";
        return { content: [{ type: "text", text: warning }, image] };
      }
      case "save_snapshot": {
        const id = String(args.id ?? "");
        const png = String(args.png_base64 ?? "");
        const bytes = store.saveSnapshot(id, png, String(args.updated_at ?? ""));
        return text(JSON.stringify({ saved: true, bytes }));
      }
      case "load_scene": {
        const id = String(args.id ?? "");
        const found = store.scenePart(id, Number(args.part ?? 0));
        if (!found) return toolError(`Quadro não encontrado: ${id}`);
        return text(JSON.stringify({ ...found, roughness: defaultRoughness }));
      }
      case "save_file": {
        const file = { id: String(args.file_id ?? ""), mimeType: String(args.mime_type ?? ""), created: typeof args.created === "number" ? args.created : undefined };
        const saved = store.saveFilePart(String(args.id ?? ""), file, Number(args.part), Number(args.parts), String(args.data ?? ""));
        return text(JSON.stringify({ saved }));
      }
      case "save_scene_part": {
        store.saveScenePart(String(args.id ?? ""), String(args.upload ?? ""), Number(args.part), String(args.data ?? ""));
        return text(JSON.stringify({ received: true }));
      }
      case "save_scene": {
        const id = String(args.id ?? "");
        const scene = typeof args.upload === "string" ? store.takeScene(id, args.upload, Number(args.parts)) : (args.scene && typeof args.scene === "object" ? args.scene : {}) as Record<string, unknown>;
        const title = typeof args.title === "string" ? args.title : undefined;
        const saved = store.saveScene(id, scene, title, typeof args.base === "string" ? args.base : undefined);
        return text(JSON.stringify({ meta: saved.meta, merged: saved.merged, missing_files: saved.missing }));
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
