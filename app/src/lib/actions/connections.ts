import { PencilIcon, PowerIcon, Trash2Icon } from "lucide-react";
import type { Connection } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de uma conexão (servidor MCP do usuário), declaradas uma vez. O alvo é só dado; quem executa é o
 * `ConnectionActionHost`, dono do editor e da confirmação de apagar. Criar e importar das CLIs são formulários
 * do painel de conexões.
 */
export type ConnectionTarget = { kind: "connection"; connection: Connection };

export const connectionOf = targetReader<ConnectionTarget>("connection", "connection");
const connection = resourceAction("connection", connectionOf);

export const CONNECTION_ACTIONS = [
  connection("connection.toggle", "contextMenu.disable", PowerIcon, [0, 0], {
    titleFor: (ctx) => connectionOf(ctx)?.connection.enabled ? "contextMenu.disable" : "contextMenu.enable",
  }),
  connection("connection.edit", "connections.menu.edit", PencilIcon, [0, 1]),
  connection("connection.delete", "connections.menu.delete", Trash2Icon, [1, 0], { destructive: true }),
];
