"""A CLI oferece consultas específicas. Pelo servidor vale o catálogo MCP."""
from av_plugin_sdk import Plugin, run, tool


def query(name, description, field):
    return tool(name, description, {
        "type": "object", "required": [field], "additionalProperties": False,
        "properties": {field: {"type": "string"}, "repo": {"type": "string"}},
    })


class Index(Plugin):
    def extension(self, ctx, method, params):
        if method != "integration/resolve":
            return NotImplemented
        mode = params["config"]["transport"]
        return {
            "transports": ["server", "cli"] if mode == "auto" else [mode],
            "tools": [
                query("search_code", "Busca código e documentação.", "query"),
                query("find_symbol", "Localiza a declaração de um símbolo.", "name"),
                query("grep", "Busca texto literal no índice.", "pattern"),
                query("find_callers", "Quem chama o símbolo.", "target"),
                query("find_callees", "O que o símbolo chama.", "target"),
                query("find_implementations", "Implementações e tipos-base.", "target"),
            ],
        }


run(Index())
