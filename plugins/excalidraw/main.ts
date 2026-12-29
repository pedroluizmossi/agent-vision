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
        "Use `list_boards`, `get_board`, `create_board` e `update_board` para criar e editar diagramas Excalidraw visíveis no app.",
    };
  },
  callTool(ctx, name, args, context) {
    return invoke(store, ctx.config, name, args, context);
  },
});
