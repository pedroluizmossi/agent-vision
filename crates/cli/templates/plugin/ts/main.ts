// Plugin {{id}} do agent-vision, gerado pelo `av plugin new`. O protocolo fica com o SDK (`av-plugin-sdk.ts`, ao
// lado, sem dependências); aqui ficam os manipuladores do que o `plugin.toml` declara em `[contributes]`.
//
// Lembretes: a saída padrão é do protocolo (nada de `console.log`; use `ctx.info(...)` ou `console.error`), o
// plugin roda no sandbox (só grava em `data/`, que também é o `HOME`, e sem rede se o manifesto não pedir) e
// roda direto no node do sistema, sem compilar.

import { type Context, type Init, type Plugin, run } from "./av-plugin-sdk.ts";
// {{#events}}
import type { Changes } from "./av-plugin-sdk.ts";
// {{/events}}
// {{#tools}}
import { type ToolList, type ToolResult, text, toolError } from "./av-plugin-sdk.ts";
// {{/tools}}
// {{#screen}}
import type { PanelRequest, PluginPanelData, UiResourceResult } from "./av-plugin-sdk.ts";
// {{/screen}}
// {{#work_items}}
import type { Project, State, WorkItem } from "./av-plugin-sdk.ts";
// {{/work_items}}
// {{#refuses}}
import { PluginError } from "./av-plugin-sdk.ts";
// {{/refuses}}
// {{#screen}}

const SCREEN_URI = "ui://{{id}}/tela.html";
// {{/screen}}

// {{#work_items}}
/** Os estados por onde um item passa. */
const STATES = [
  { id: "todo", label: "A fazer" },
  { id: "doing", label: "Fazendo" },
  { id: "done", label: "Feito" },
];

/** Itens de exemplo, em memória: troque pela consulta ao serviço de verdade. */
const items: WorkItem[] = [
  { id: "ITEM-1", title: "Primeiro item", kind: "Tarefa", state: "todo" },
  { id: "ITEM-2", title: "Segundo item", kind: "Bug", state: "doing" },
];

function find(id: string): WorkItem {
  const item = items.find((i) => i.id === id);
  if (!item) throw PluginError.invalidParams(`item não encontrado: ${id}`);
  return item;
}

// {{/work_items}}
const plugin: Plugin = {
  initialize(ctx: Context, init: Init) {
    ctx.info(`${init.plugin.id} ${init.plugin.version} no ar`);
    return { name: "{{id}}" };
  },
  // {{#events}}

  /** Um lote do feed: terminar sem erro confirma. Uma mudança pode chegar de novo (mesmo `seq`). */
  changes(ctx: Context, batch: Changes) {
    if (batch.reset) ctx.warn("o feed perdeu mudanças: releia as listas pela API");
    for (const change of batch.changes) {
      ctx.info(`tarefa ${change.task_id} ${change.kind}: ${change.from_status ?? "-"} -> ${change.to_status ?? "-"}`);
    }
  },
  // {{/events}}
  // {{#tools}}

  /** As ferramentas que os agents veem como `{{id}}__<nome>`. */
  tools(): ToolList {
    return {
      tools: [
        {
          name: "eco",
          description: "Devolve o texto recebido, com o prefixo da configuração.",
          inputSchema: { type: "object", properties: { texto: { type: "string" } }, required: ["texto"] },
        },
        { name: "contar_tarefas", description: "Conta as tarefas do agent-vision por estado.", inputSchema: { type: "object", properties: {} } },
      ],
      instructions: "Ferramentas do plugin {{id}}.",
    };
  },

  async callTool(ctx: Context, name: string, args: Record<string, unknown>): Promise<ToolResult> {
    if (name === "eco") {
      const prefix = typeof ctx.config.prefixo === "string" ? ctx.config.prefixo : "";
      return text(`${prefix}${typeof args.texto === "string" ? args.texto : ""}`);
    }
    if (name === "contar_tarefas") {
      // A ponte para a API do daemon: só as rotas dos escopos do manifesto (aqui, `tasks:read`).
      const reply = await ctx.get("/api/tasks/counts");
      if (reply.status !== 200) return toolError(`a API respondeu ${reply.status}`);
      return text(JSON.stringify(reply.body));
    }
    return toolError(`ferramenta desconhecida: ${name}`);
  },
  // {{/tools}}
  // {{#screen}}

  /** A tela declarada em `actions`: um bloco só, que ocupa o painel inteiro. */
  panel(_ctx: Context, request: PanelRequest): PluginPanelData {
    if (request.id !== "tela") throw PluginError.invalidParams(`ação desconhecida: ${request.id}`);
    return { blocks: [{ type: "mcp_app", uri: SCREEN_URI, title: "{{label}}", full_bleed: true }] };
  },

  readResource(_ctx: Context, uri: string): UiResourceResult {
    if (uri !== SCREEN_URI) throw PluginError.invalidParams(`recurso desconhecido: ${uri}`);
    return { contents: [{ uri, mimeType: "text/html;profile=mcp-app", file: "ui/tela.html" }] };
  },
  // {{/screen}}
  // {{#work_items}}

  /** Os itens abertos, mais recentes primeiro (até 50). Vale para todo projeto: use `project` para escolher. */
  listWorkItems(_ctx: Context, _project: Project, query: string | null): WorkItem[] {
    const q = (query ?? "").toLowerCase();
    return items.filter((i) => i.title.toLowerCase().includes(q) || i.id.toLowerCase() === q);
  },

  getWorkItem(_ctx: Context, project: Project, id: string): WorkItem | null {
    const item = items.find((i) => i.id === id);
    return item ? { ...item, body: `Descrição do item no projeto ${project.name}.` } : null;
  },

  commentWorkItem(_ctx: Context, _project: Project, id: string, body: string) {
    const item = find(id);
    item.comments = [...(item.comments ?? []), { author: "{{id}}", body }];
  },

  workItemStates(_ctx: Context, _project: Project, id: string): State[] {
    const item = find(id);
    return STATES.map((s) => ({ ...s, current: s.id === item.state }));
  },

  setWorkItemState(_ctx: Context, _project: Project, id: string, state: string) {
    if (!STATES.some((s) => s.id === state)) throw PluginError.invalidParams(`estado desconhecido: ${state}`);
    find(id).state = state;
  },
  // {{/work_items}}

  shutdown(ctx: Context) {
    ctx.info("encerrando");
  },
};

void run(plugin);
