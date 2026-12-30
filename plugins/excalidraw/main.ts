import { run, PluginError } from "./av-plugin-sdk.ts";
import { BoardStore } from "./store.ts";
import { BOARD_UI_URI, catalog, invoke } from "./tools.ts";

let store: BoardStore;

void run({
  initialize(_, init) {
    store = new BoardStore(init.data_dir);
    return { name: "Excalidraw" };
  },
  panel(_, request, screen) {
    if (!screen || request.id !== "board") {
      throw PluginError.invalidParams("Ação desconhecida.");
    }
    return {
      text: "",
      blocks: [
        {
          type: "mcp_app",
          uri: BOARD_UI_URI,
          title: "Excalidraw",
          full_bleed: true,
        },
      ],
    };
  },
  readResource(_, uri) {
    if (uri !== BOARD_UI_URI) {
      throw PluginError.invalidParams(`Recurso desconhecido: ${uri}`);
    }
    return {
      contents: [
        {
          uri: BOARD_UI_URI,
          mimeType: "text/html;profile=mcp-app",
          file: "ui/board.html",
        },
      ],
    };
  },
  tools() {
    return {
      tools: catalog(),
      instructions:
        "Use `list_boards`, `get_board`, `create_board` e `update_board` para criar e editar diagramas Excalidraw visíveis no app. Ligue as formas com setas presas (`from` e `to` com os ids), em vez de calcular os pontos, e separe as partes de um diagrama grande com molduras (`frame` com `children`). `add_image` põe no quadro uma imagem da pasta da tarefa. Para tentar uma variação, `duplicate_board` antes. Depois de desenhar ou alterar um quadro, você pode chamar `get_board_image` para ver o PNG renderizado e corrigir sobreposições ou alinhamentos. A imagem só é refeita com o quadro aberto no app: se o resultado avisar que ela é antiga, não a use para conferir a mudança.",
    };
  },
  callTool(ctx, name, args, context) {
    return invoke(store, ctx.config, name, args, context);
  },
});
