# 0007. Orquestração entre agents pelo MCP do próprio daemon, não ACP

- **Estado:** aceita
- **Data:** 2026-11-24 (commit `1c5b1a6`)

## Contexto

Um agent rodando uma tarefa precisa poder delegar subtarefas a outros agents, esperar, ler o resultado
e mesclar o trabalho. Para isso as CLIs precisam receber ferramentas novas. Duas formas foram
consideradas: dirigir as CLIs pelo ACP (Agent Client Protocol) ou expor as ferramentas por MCP, que as
três CLIs já aceitam. O mantenedor avaliou o ACP e o descartou como inadequado para o projeto; o motivo
detalhado não foi registrado.

## Decisão

O daemon é um servidor MCP (Streamable HTTP, sem sessão, só JSON-RPC por POST) em `/mcp/{id da tarefa}`,
e cada CLI recebe esse endpoint ao abrir: `--mcp-config` no Claude Code, `-c mcp_servers.agent_vision.*`
no Codex e, no Oh My Pi, que não aceita servidor MCP por execução, uma extensão equivalente
(`--extension` + `AV_MCP_URL`). Para manter uma sessão viva com uma CLI, só os protocolos nativos de cada
uma entram em consideração (`claude` com `stream-json`, `codex app-server`, `omp --mode rpc`), não o ACP.

## Consequências

- As ferramentas saem de uma tabela só (`TOOLS` em `crates/core/src/orchestration.rs`), fonte do JSON
  Schema do MCP e da extensão do Oh My Pi.
- O id no caminho identifica quem chama: uma tarefa só alcança as próprias subtarefas, e a autonomia de
  uma subtarefa nunca passa da do pai.
- A permissão é conferida também no `tools/call`: uma tarefa que só lê não delega nem sabendo o nome da
  ferramenta.
- Sem terminal ninguém aprova a chamada, então cada adapter entrega as ferramentas já liberadas.
- O mesmo endpoint serve as outras ferramentas da tarefa: code-index e ai-memory (quando o preset liga),
  conexões, skills e ferramentas de plugins, pelas fontes de ferramentas
  ([0011](0011-plugins-fora-do-processo-e-identidades.md), [0013](0013-conexoes-e-skills-no-daemon.md)).
- Ver [Orquestração](../../guias/orquestracao.md) e a [referência MCP](../../referencia/mcp.md).
