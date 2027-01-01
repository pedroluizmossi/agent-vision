"""SDK dos plugins do agent-vision em Python: um arquivo só, só com a biblioteca padrão.

O ``av plugin new --lang python`` copia este arquivo para dentro do plugin, ao lado do ``main.py``: no sandbox não
há rede nem ``pip`` de fora da pasta do plugin. Roda no ``python3`` do sistema (3.9 ou mais novo).

O protocolo (docs/referencia/plugins.md): JSON-RPC 2.0 na entrada e na saída padrão, uma mensagem por linha. Este
SDK lê as linhas, atende cada pedido do daemon numa thread (pedidos simultâneos), casa as respostas dos pedidos
``api`` pelo ``id`` e escreve as respostas. Você herda de ``Plugin``, sobrescreve só os métodos do que o manifesto
declara em ``[contributes]`` e chama ``run``.

Regras:

- A saída padrão é do protocolo: nada de ``print`` num plugin. Use ``ctx.info(...)`` (vai para o log do plugin, com
  nível) ou ``print(..., file=sys.stderr)`` (a saída de erro também vai para o log).
- ``shutdown`` chama ``Plugin.shutdown``, responde e faz ``run`` voltar: o programa termina, como o daemon espera.
- ``config_changed`` atualiza ``ctx.config`` antes de chamar ``Plugin.config_changed``.
- Método que o plugin não implementa responde o erro -32601.
"""

import json
import sys
import threading
import time

API_VERSION = 1

# Códigos de erro do JSON-RPC e do agent-vision.
PLUGIN_ERROR = 1  # erro do próprio plugin (fora da faixa reservada do JSON-RPC)
INVALID_PARAMS = -32602
METHOD_NOT_FOUND = -32601
INTERNAL = -32603
CLOSED = -32000  # a conexão fechou antes da resposta
TIMEOUT = -32001  # o outro lado não respondeu no prazo
BUSY = -32002  # pedidos demais ao mesmo tempo
REFUSED = -32003  # a ponte recusou o pedido `api`
# Respostas de um provedor (`docs/referencia/provedores.md`).
INVALID = 400  # um estado que o item não aceita, uma configuração incompleta
NOT_FOUND = 404  # o item, o repositório ou o pull request não existe
CONFLICT = 409  # o destino mudou desde que a operação começou
DISABLED = 410  # o recurso está desligado no serviço (as issues de um repositório)
NOT_CONFIGURED = 412  # falta o servidor, o programa ou o login do serviço nesta máquina

# Prazo de um pedido `api` (o da ponte é 330 s).
API_TIMEOUT = 340.0


class PluginError(Exception):
    """Um erro JSON-RPC: o que um manipulador levanta e o que um pedido ``api`` pode receber."""

    def __init__(self, message, code=PLUGIN_ERROR):
        super().__init__(message)
        self.code = code
        self.message = message

    @classmethod
    def invalid_params(cls, message):
        return cls(message, INVALID_PARAMS)

    @classmethod
    def method_not_found(cls, method):
        return cls("método desconhecido: %s" % method, METHOD_NOT_FOUND)


def text(value):
    """Um texto como resultado de ferramenta."""
    return {"content": [{"type": "text", "text": value}]}


def tool_error(value):
    """Erro da ferramenta (o agent vê a mensagem; não é erro de protocolo)."""
    result = text(value)
    result["isError"] = True
    return result


def tool(name, description, input_schema, read_only=None):
    """Uma ferramenta MCP (o nome final é ``<id do plugin>__<name>``). ``read_only`` diz se ela só consulta: a que diz
    ``False`` não chega à tarefa que só lê."""
    made = {"name": name, "description": description, "inputSchema": input_schema}
    if read_only is not None:
        made["annotations"] = {"readOnlyHint": read_only}
    return made


class Plugin:
    """Os manipuladores do que o daemon pede. Sobrescreva só os do que o manifesto declara."""

    def extension(self, ctx, method, params):
        """Devolva NotImplemented para usar o manipulador original."""
        return NotImplemented

    def notify(self, ctx, method, params):
        """Notificações event e schedule."""

    def initialize(self, ctx, init):
        """O primeiro pedido. Devolva um dict qualquer (o daemon só registra). Erro deixa o plugin ``crashed``."""
        return {}

    def changes(self, ctx, changes):
        """Um lote do feed (``events``): voltar sem erro confirma o lote; erro faz o daemon repetir."""
        raise PluginError.method_not_found("changes")

    def tools(self, ctx):
        """``tools/list``: ``{"tools": [tool(...)], "instructions": "..."}``."""
        raise PluginError.method_not_found("tools/list")

    def call_tool(self, ctx, name, arguments):
        """``tools/call``, pelo nome sem o prefixo ``<id>__``: devolva ``text(...)`` ou ``tool_error(...)``."""
        raise PluginError.method_not_found("tools/call")

    def call_tool_in(self, ctx, name, arguments, context):
        """Como ``call_tool``, com o ``context`` da chamada (``autonomy``, ``task_id``, ``project_id`` e a
        ``config`` do projeto), que o plugin deve conferir. O padrão ignora o contexto."""
        return self.call_tool(ctx, name, arguments)

    def list_work_items(self, ctx, project, query):
        """``work_items/list``: os itens abertos, mais recentes primeiro (até 50)."""
        raise PluginError.method_not_found("work_items/list")

    def get_work_item(self, ctx, project, item_id):
        """``work_items/get``: o item com descrição e comentários, ou ``None``."""
        raise PluginError.method_not_found("work_items/get")

    def comment_work_item(self, ctx, project, item_id, body):
        raise PluginError.method_not_found("work_items/comment")

    def work_item_states(self, ctx, project, item_id):
        """``work_items/states``: ``[{"id", "label", "current"}]``."""
        raise PluginError.method_not_found("work_items/states")

    def set_work_item_state(self, ctx, project, item_id, state):
        raise PluginError.method_not_found("work_items/set_state")

    def config_changed(self, ctx, config):
        """O usuário salvou a configuração (o novo valor já está em ``ctx.config``)."""

    def shutdown(self, ctx):
        """O daemon vai encerrar o plugin: grave o que precisar."""


class Context:
    """O lado do plugin da conexão: a ponte para a API do daemon, o log e o que o ``initialize`` trouxe."""

    def __init__(self, out):
        self._out = out
        self._credentials = {}
        self._lock = threading.Lock()
        self._pending = {}
        self._pending_lock = threading.Lock()
        self._next_id = 1
        self._closed = False
        self.config = {}
        self.plugin = None
        self.data_dir = None

    def send(self, message):
        # NaN e infinito não são JSON: o daemon ignoraria a linha e esperaria o prazo inteiro. Aqui, viram erro na hora.
        line = json.dumps(message, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
        with self._lock:
            self._out.write(line + "\n")
            self._out.flush()

    def log(self, level, message):
        """Uma linha no log do plugin. ``level``: ``debug``, ``info``, ``warn`` ou ``error``."""
        self.send({"jsonrpc": "2.0", "method": "log", "params": {"level": level, "message": str(message)}})

    def debug(self, message):
        self.log("debug", message)

    def info(self, message):
        self.log("info", message)

    def warn(self, message):
        self.log("warn", message)

    def error(self, message):
        self.log("error", message)

    def api(self, method, path, query=None, body=None):
        """Chama a API REST do daemon pela ponte, com a identidade do plugin (fora dos escopos aprovados,
        ``status`` 403). Devolve ``{"status": ..., "body": ...}``. Espera a resposta: chame de um manipulador."""
        params = {"method": method, "path": path}
        if query is not None:
            params["query"] = query
        if body is not None:
            params["body"] = body
        return self._request("api", params)

    def credential(self, name):
        return self._credentials.get(name)

    def read_file(self, project_id, path):
        return self._request("project/read", {"project_id": project_id, "path": path})

    def https_get(self, url):
        return self._request("https/get", {"url": url})

    def fire(self, trigger, key, title, url=None, body=None, project_id=None):
        """Avisa de um evento que o manifesto declara em ``[[contributes.triggers]]``: os bots em que o usuário o escolheu
        rodam. ``key`` distingue um acontecimento do outro (o id do alerta): o mesmo não dispara de novo. ``title``, ``url`` e
        ``body`` chegam ao agent como dados de terceiros. Devolve quantas execuções abriram."""
        event = {"trigger": trigger, "key": key, "title": title, "url": url, "body": body, "project_id": project_id}
        return self._request("triggers/fire", {k: v for k, v in event.items() if v is not None})["fired"]

    def http(self, method, url, headers=None, json=None, save=False, form=None):
        """Um pedido HTTPS a um domínio liberado em ``http`` (Acessos e extensões). A credencial é posta pelo daemon, e o
        plugin não a vê. ``json``: o corpo; um ``{"$file": id}`` vira o conteúdo do arquivo em base64. ``form``: os
        campos de um formulário com arquivo, no lugar de ``json``; um arquivo do daemon é ``{"$file": id, "name": "fala.wav",
        "type": "audio/wav"}``. ``save``: a resposta fica num arquivo do daemon. Devolve ``{"status": ..., "text": ..., "file": ...}``."""
        params = {"method": method, "url": url, "headers": headers or {}, "save": save}
        if json is not None:
            params["json"] = json
        if form is not None:
            params["form"] = form
        return self._request("http/request", params)

    def _request(self, method, params):
        with self._pending_lock:
            if self._closed:
                raise PluginError("a conexão com o daemon fechou", CLOSED)
            request_id = self._next_id
            self._next_id += 1
            waiting = [threading.Event(), None]
            self._pending[request_id] = waiting
        try:
            self.send({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
            answered = waiting[0].wait(API_TIMEOUT)
        finally:
            # Também quando os parâmetros não viram JSON: um pendente que ninguém responde seguraria o ``shutdown``.
            with self._pending_lock:
                self._pending.pop(request_id, None)
        if not answered:
            raise PluginError("o daemon não respondeu ao pedido api", TIMEOUT)
        reply = waiting[1]
        error = reply.get("error")
        if error:
            raise PluginError(error.get("message", "erro sem mensagem"), error.get("code", INTERNAL))
        return reply.get("result")

    def get(self, path, query=None):
        return self.api("GET", path, query=query)

    def post(self, path, body):
        return self.api("POST", path, body=body)

    def put(self, path, body):
        return self.api("PUT", path, body=body)

    def delete(self, path):
        return self.api("DELETE", path)

    def _waiting(self):
        """Há um pedido à API sem resposta."""
        with self._pending_lock:
            return any(not waiting[0].is_set() for waiting in self._pending.values())

    def _deliver(self, message):
        with self._pending_lock:
            waiting = self._pending.get(message.get("id"))
        if waiting is not None:
            waiting[1] = message
            waiting[0].set()

    def _close(self):
        with self._pending_lock:
            self._closed = True
            pending = list(self._pending.values())
        for waiting in pending:
            waiting[1] = {"error": {"code": CLOSED, "message": "a conexão com o daemon fechou"}}
            waiting[0].set()


def _dispatch(plugin, ctx, method, params):
    if method != "initialize" and hasattr(plugin, "extension"):
        result = plugin.extension(ctx, method, params)
        if result is not NotImplemented:
            return result
    project = dict(params.get("project") or {})
    if isinstance(params.get("config"), dict):
        # A configuração efetiva para este projeto (a global com as chaves do projeto por cima).
        project["config"] = params["config"]
    item_id = str(params.get("id", ""))
    if method == "initialize":
        ctx.config = params.get("config") or {}
        ctx._credentials = params.get("credentials") or {}
        ctx.plugin = params.get("plugin")
        ctx.data_dir = params.get("data_dir")
        info = plugin.initialize(ctx, params)
        reply = dict(info) if isinstance(info, dict) else {}
        protocol = params.get("protocol")
        if isinstance(protocol, dict) and protocol.get("version") == "1.1":
            reply.setdefault("protocol", protocol)
        return reply
    if method in ("event", "schedule"):
        plugin.notify(ctx, method, params)
        return {}
    if method == "changes":
        plugin.changes(ctx, params)
        return {}
    if method == "tools/list":
        return plugin.tools(ctx)
    if method == "tools/call":
        if not isinstance(params.get("name"), str):
            raise PluginError.invalid_params("falta `name`")
        context = params.get("context") if isinstance(params.get("context"), dict) else {}
        call = getattr(plugin, "call_tool_in", None)
        if call is None:
            return plugin.call_tool(ctx, params["name"], params.get("arguments") or {})
        return call(ctx, params["name"], params.get("arguments") or {}, context)
    if method == "work_items/list":
        query = params.get("query")
        return {"items": plugin.list_work_items(ctx, project, query if isinstance(query, str) else None)}
    if method == "work_items/get":
        return {"item": plugin.get_work_item(ctx, project, item_id)}
    if method == "work_items/comment":
        if not isinstance(params.get("body"), str):
            raise PluginError.invalid_params("falta `body`")
        plugin.comment_work_item(ctx, project, item_id, params["body"])
        return {}
    if method == "work_items/states":
        return {"states": plugin.work_item_states(ctx, project, item_id)}
    if method == "work_items/set_state":
        if not isinstance(params.get("state"), str):
            raise PluginError.invalid_params("falta `state`")
        plugin.set_work_item_state(ctx, project, item_id, params["state"])
        return {}
    raise PluginError.method_not_found(method)


def _answer(plugin, ctx, request_id, method, params):
    try:
        ctx.send({"jsonrpc": "2.0", "id": request_id, "result": _dispatch(plugin, ctx, method, params)})
    except PluginError as e:
        ctx.send({"jsonrpc": "2.0", "id": request_id, "error": {"code": e.code, "message": e.message}})
    except Exception as e:  # noqa: BLE001 - qualquer falha do manipulador vira erro do pedido
        ctx.send({"jsonrpc": "2.0", "id": request_id, "error": {"code": INTERNAL, "message": "%s: %s" % (type(e).__name__, e)}})


def _config_changed(plugin, ctx, config):
    try:
        plugin.config_changed(ctx, config)
    except Exception as e:  # noqa: BLE001 - uma falha do manipulador não derruba o plugin
        print("av-plugin-sdk: config_changed falhou: %s" % e, file=sys.stderr)


def _shutdown(plugin, ctx, request_id):
    try:
        plugin.shutdown(ctx)
    except Exception as e:  # noqa: BLE001 - ainda responde e fecha a conexão
        print("av-plugin-sdk: shutdown falhou: %s" % e, file=sys.stderr)
    ctx.send({"jsonrpc": "2.0", "id": request_id, "result": None})


def run(plugin, stdin=None, stdout=None):
    """Roda o plugin na entrada e na saída padrão até o ``shutdown`` (ou até a entrada fechar)."""
    stdin = stdin or sys.stdin
    ctx = Context(stdout or sys.stdout)
    closing = None
    while True:
        if closing is not None:
            # O ``shutdown`` roda à parte. Só se lê enquanto ele espera uma resposta da API: a leitura bloqueia, e o
            # plugin precisa sair assim que ele acabar.
            while closing.is_alive() and not ctx._waiting():
                time.sleep(0.005)
            if not closing.is_alive():
                break
        line = stdin.readline()
        if not line:
            break
        if not line.strip():
            continue
        try:
            message = json.loads(line)
        except ValueError:
            print("av-plugin-sdk: linha que não é JSON ignorada", file=sys.stderr)
            continue
        if not isinstance(message, dict):
            continue
        method = message.get("method")
        request_id = message.get("id")
        params = message.get("params") or {}
        if method is None and request_id is not None:
            ctx._deliver(message)
        elif method == "shutdown" and request_id is not None:
            if closing is None:
                closing = threading.Thread(target=_shutdown, args=(plugin, ctx, request_id), daemon=True)
                closing.start()
        elif method is not None and request_id is None:
            if method in ("event", "schedule") and hasattr(plugin, "notify"):
                threading.Thread(target=plugin.notify, args=(ctx, method, params), daemon=True).start()
            if method == "config_changed":
                # Fora do laço de leitura: o manipulador pode chamar ``ctx.api``, cuja resposta chega por aqui.
                ctx.config = params.get("config") or {}
                threading.Thread(target=_config_changed, args=(plugin, ctx, ctx.config), daemon=True).start()
        elif method is not None:
            threading.Thread(target=_answer, args=(plugin, ctx, request_id, method, params), daemon=True).start()
    ctx._close()
    if closing is not None:
        closing.join()
