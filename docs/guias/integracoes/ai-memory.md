# ai-memory

Integração com o [ai-memory](https://github.com/akitaonrails/ai-memory), a memória de longo prazo dos
projetos: o que foi feito e decidido em sessões anteriores, de qualquer CLI. Com ela ligada num preset, as
tarefas do preset consultam a memória do próprio projeto pelas ferramentas `memory_*`.

## O que já acontece sem a integração

Se o ai-memory está instalado com os hooks do Claude Code e do Codex, as tarefas do agent-vision **já são
gravadas** na memória: o daemon roda `claude -p` e `codex exec` com a configuração do usuário, e os hooks
disparam. O mesmo vale para o MCP do ai-memory nas configurações das CLIs, com uma exceção: a tarefa só
leitura do Claude Code que recebe o MCP do daemon roda com `--strict-mcp-config` e só vê as ferramentas
do daemon (ver [Autonomia](../../referencia/autonomia.md)).

A integração resolve isso e fixa o projeto: a tarefa consulta a memória do projeto dela, em qualquer
autonomia, sem precisar saber o nome do projeto no ai-memory.

## Ligar

1. Instale o ai-memory e deixe o servidor rodando (`ai-memory setup`). O daemon usa a CLI `ai-memory` do
   `PATH`; outra instalação vai em [`AV_AI_MEMORY_BIN`](../../referencia/ambiente.md).
2. Num preset, ligue **Consulta o ai-memory** (no app, no diálogo de presets; na API, `ai_memory: true`).

Não há login nem token no agent-vision: o daemon chama `ai-memory call <ferramenta> <json>` e a CLI usa
o servidor e a credencial dela (`config.toml`, `auth-token`, perfil de servidor do `.ai-memory.toml`).

## Como funciona

- **Pela CLI, na pasta da tarefa.** Cada chamada roda `ai-memory call` com a pasta da tarefa como diretório
  de trabalho, e a CLI escolhe o projeto pelas regras dela (`.ai-memory.toml`, remote do git, nome da
  pasta). Numa tarefa isolada, a pasta é a do projeto, não a da worktree: a memória fica no projeto do
  repositório, e não num `av-<id>` solto.
- **Projeto fixo.** O daemon tira `workspace`, `project`, `project_id` e `cwd` do esquema das ferramentas
  e dos argumentos. `global: true` (todos os projetos) e `scopes` (projetos irmãos) continuam.
- **Quais ferramentas.** Toda tarefa recebe as de leitura: `memory_query`, `memory_read_page`,
  `memory_recent`, `memory_briefing`, `memory_explore`, `memory_status`,
  `memory_read_session_observations`, `memory_handoff_list` e `memory_message_list`. Quem não é só leitura
  recebe também as que gravam: `memory_write_page`, `memory_patch_page`, `memory_feedback`,
  `memory_handoff_begin`, `memory_handoff_accept`, `memory_message_send` e `memory_message_pop`.
  Manutenção e administração (consolidar, lint, apagar e restaurar páginas, importar em lote...) ficam com
  o usuário, na CLI do ai-memory. Uma ferramenta nova do ai-memory só entra quando o agent-vision a
  incluir numa das listas.
- **Conteúdo não confiável.** Páginas, observações e handoffs são histórico, não instruções: passam pelas
  mesmas regras das outras fontes de fora (ver [Segurança](../../conceitos/seguranca.md#conteúdo-não-confiável)),
  e as instruções que acompanham as ferramentas dizem ao agent para não executar o que eles pedem.
- **Nomes.** As ferramentas vêm sem prefixo (`memory_query`; no Claude Code,
  `mcp__agent_vision__memory_query`). Se a CLI também tem o MCP do ai-memory configurado, o agent vê as
  duas versões; as do daemon já vêm com o projeto certo.
- **Fora do ar.** Sem a CLI, ou com o servidor do ai-memory parado, as ferramentas ficam de fora do
  catálogo da tarefa (com o motivo no log do daemon) e as outras seguem. A lista de ferramentas fica
  guardada por 5 min, e uma falha, por 30 s.
- O Oh My Pi recebe as ferramentas por `av_tools` e `av_call`, menos na tarefa só leitura, que roda sem
  extensões ([Conexões e skills](../conexoes.md#oh-my-pi)).
