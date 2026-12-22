# ai-memory

Integração com o [ai-memory](https://github.com/akitaonrails/ai-memory), a memória de longo prazo dos
projetos: o que foi feito e decidido em sessões anteriores, de qualquer CLI. Com ela ligada num preset, as
tarefas do preset consultam a memória do próprio projeto pelas ferramentas `memory_*`.

## Verificar a conexão

Em **Configurações → Sistema → CLIs e ferramentas**, procure **ai-memory** e clique em **Verificar conexão**.
O daemon usa a CLI instalada para consultar o servidor configurado. A linha mostra a versão da CLI e o endereço
do servidor quando disponíveis. Se o acesso for recusado, confira a autenticação na CLI. Se o diagnóstico
for inconclusivo, rode `ai-memory doctor --json` no terminal para ver os detalhes. O app não recebe o relatório completo.

## O que já acontece sem a integração

Se o ai-memory está instalado com os hooks do Claude Code e do Codex, as tarefas do agent-vision **já são
gravadas** na memória: o daemon roda `claude -p` e `codex exec` com a configuração do usuário, e os hooks
disparam. O mesmo vale para o MCP do ai-memory nas configurações das CLIs, com uma exceção: a tarefa só
leitura do Claude Code que recebe o MCP do daemon roda com `--strict-mcp-config` e só vê as ferramentas
do daemon (ver [Autonomia](../../referencia/autonomia.md)).

A integração resolve isso e fixa o projeto: a tarefa consulta a memória do projeto dela, em qualquer
autonomia, sem precisar saber o nome do projeto no ai-memory.

## Ligar

1. Instale o ai-memory e deixe o servidor rodando (`ai-memory setup`).
2. No Linux, instale e habilite o [plugin oficial](../plugins.md#ferramentas-externas) e selecione **ai-memory** no preset. No Windows, ligue **Consulta o ai-memory** no preset.

## Como funciona

- **Automático** tenta o servidor e recorre à CLI durante a descoberta. Uma chamada já enviada nunca é repetida por outro transporte.
- **Servidor MCP** usa `/mcp` da instalação padrão (`AI_MEMORY_DATA_DIR` ou a pasta de dados do ai-memory). Lê `config.toml`, `AI_MEMORY_SERVER_URL` ou `AI_MEMORY_BIND` e a credencial local. HTTP sem TLS só em loopback. Para preservar o escopo, consulta `ai-memory doctor --json` na pasta da tarefa. Se o projeto apontar para outro servidor, use **CLI**. Para operar sem o executável, defina `project` e opcionalmente `workspace` em **Acessos e extensões → Projetos**, dentro de `config` do projeto. A credencial não entra no pacote nem no banco do AV.
- **CLI** usa `ai-memory call` na pasta original da tarefa, inclusive em worktrees. A CLI resolve servidor, autenticação e projeto. O executável vem do PATH ou de [`AV_AI_MEMORY_BIN`](../../referencia/ambiente.md).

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
- **Nomes.** No Linux as ferramentas do plugin têm o prefixo `ai-memory__`, por exemplo `ai-memory__memory_query`. No Windows continuam sem prefixo. O MCP próprio da CLI pode oferecer outra cópia.
- **Indisponibilidade.** Uma falha de descoberta aparece nas ferramentas ignoradas da tarefa. As demais fontes continuam disponíveis.
- O Oh My Pi recebe as ferramentas por `av_tools` e `av_call`
  ([Conexões e skills](../conexoes.md#oh-my-pi)).
