"""Plugin {{id}} do agent-vision, gerado pelo ``av plugin new``.

O protocolo fica com o SDK (``av_plugin_sdk.py``, ao lado, só com a biblioteca padrão); aqui ficam os
manipuladores do que o ``plugin.toml`` declara em ``[contributes]``.

Lembretes: a saída padrão é do protocolo (nada de ``print``; use ``ctx.info(...)`` ou ``sys.stderr``), o plugin
roda no sandbox (só grava em ``data/``, que também é o ``HOME``, e sem rede se o manifesto não pedir) e cada pedido
do daemon chega numa thread própria.
"""

import json
import threading

from av_plugin_sdk import Plugin, PluginError, run, text, tool, tool_error

# {{#screen}}
SCREEN_URI = "ui://{{id}}/tela.html"

# {{/screen}}
# {{#work_items}}
# Os estados por onde um item passa.
STATES = [{"id": "todo", "label": "A fazer"}, {"id": "doing", "label": "Fazendo"}, {"id": "done", "label": "Feito"}]

# {{/work_items}}


class MeuPlugin(Plugin):
    def __init__(self):
        self.lock = threading.Lock()
        # {{#work_items}}
        # Itens de exemplo, em memória: troque pela consulta ao serviço de verdade.
        self.items = [
            {"id": "ITEM-1", "title": "Primeiro item", "kind": "Tarefa", "state": "todo"},
            {"id": "ITEM-2", "title": "Segundo item", "kind": "Bug", "state": "doing"},
        ]
        # {{/work_items}}

    def initialize(self, ctx, init):
        ctx.info("%s %s no ar" % (init["plugin"]["id"], init["plugin"]["version"]))
        return {"name": "{{id}}"}
    # {{#events}}

    def changes(self, ctx, batch):
        """Um lote do feed: voltar sem erro confirma. Uma mudança pode chegar de novo (mesmo ``seq``)."""
        if batch.get("reset"):
            ctx.warn("o feed perdeu mudanças: releia as listas pela API")
        for change in batch.get("changes", []):
            ctx.info("tarefa %s %s: %s -> %s" % (
                change.get("task_id"), change.get("kind"), change.get("from_status") or "-", change.get("to_status") or "-"))
    # {{/events}}
    # {{#tools}}

    def tools(self, ctx):
        """As ferramentas que os agents veem como ``{{id}}__<nome>``."""
        return {
            "tools": [
                tool("eco", "Devolve o texto recebido, com o prefixo da configuração.",
                     {"type": "object", "properties": {"texto": {"type": "string"}}, "required": ["texto"]}),
                tool("contar_tarefas", "Conta as tarefas do agent-vision por estado.", {"type": "object", "properties": {}}),
            ],
            "instructions": "Ferramentas do plugin {{id}}.",
        }

    def call_tool(self, ctx, name, arguments):
        if name == "eco":
            prefix = ctx.config.get("prefixo") or ""
            return text("%s%s" % (prefix, arguments.get("texto", "")))
        if name == "contar_tarefas":
            # A ponte para a API do daemon: só as rotas dos escopos do manifesto (aqui, `tasks:read`).
            reply = ctx.get("/api/tasks/counts")
            if reply["status"] != 200:
                return tool_error("a API respondeu %s" % reply["status"])
            return text(json.dumps(reply["body"], ensure_ascii=False))
        return tool_error("ferramenta desconhecida: %s" % name)
    # {{/tools}}
    # {{#screen}}

    def extension(self, ctx, method, params):
        """A tela declarada em ``actions``: um bloco só, que ocupa o painel inteiro, e o HTML dele."""
        if method == "ui/render" and params.get("id") == "tela":
            return {"blocks": [{"type": "mcp_app", "uri": SCREEN_URI, "title": "{{label}}", "full_bleed": True}]}
        if method == "resources/read" and params.get("uri") == SCREEN_URI:
            return {"contents": [{"uri": SCREEN_URI, "mimeType": "text/html;profile=mcp-app", "file": "ui/tela.html"}]}
        return NotImplemented
    # {{/screen}}
    # {{#work_items}}

    def _find(self, item_id):
        for item in self.items:
            if item["id"] == item_id:
                return item
        raise PluginError.invalid_params("item não encontrado: %s" % item_id)

    def list_work_items(self, ctx, project, query):
        """Os itens abertos, mais recentes primeiro (até 50). Vale para todo projeto: use ``project`` para escolher."""
        q = (query or "").lower()
        with self.lock:
            return [i for i in self.items if q in i["title"].lower() or i["id"].lower() == q]

    def get_work_item(self, ctx, project, item_id):
        with self.lock:
            for item in self.items:
                if item["id"] == item_id:
                    return dict(item, body="Descrição do item no projeto %s." % project.get("name"))
        return None

    def comment_work_item(self, ctx, project, item_id, body):
        with self.lock:
            self._find(item_id).setdefault("comments", []).append({"author": "{{id}}", "body": body})

    def work_item_states(self, ctx, project, item_id):
        with self.lock:
            current = self._find(item_id)["state"]
        return [dict(s, current=s["id"] == current) for s in STATES]

    def set_work_item_state(self, ctx, project, item_id, state):
        if not any(s["id"] == state for s in STATES):
            raise PluginError.invalid_params("estado desconhecido: %s" % state)
        with self.lock:
            self._find(item_id)["state"] = state
    # {{/work_items}}

    def shutdown(self, ctx):
        ctx.info("encerrando")


if __name__ == "__main__":
    run(MeuPlugin())
