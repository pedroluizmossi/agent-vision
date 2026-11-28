# Autonomia

O que cada nível de `--autonomy` libera em cada CLI, e como a função e as instruções chegam a ela. As
opções saem de `build_invocation` em `crates/core/src/adapters.rs`.

## Níveis por CLI

| `--autonomy`    | Claude Code                      | Codex                                        | Oh My Pi                                                                 |
| --------------- | -------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------ |
| `read-only`     | `--permission-mode plan`         | `-s read-only`                               | `--tools=read,grep,glob --no-extensions --approval-mode=always-ask`: só ferramentas de leitura, extensões desativadas |
| `edit` (padrão) | `--permission-mode acceptEdits`  | `-s workspace-write`                         | `--approval-mode=write`: escrita **sem sandbox**                         |
| `full`          | `--dangerously-skip-permissions` | `--dangerously-bypass-approvals-and-sandbox` | `--approval-mode=yolo`                                                   |

- No Codex, ao retomar uma sessão (`exec resume`, que não aceita `-s`), a sandbox vai por config:
  `-c sandbox_mode="read-only"` ou `"workspace-write"`. O `full` usa a mesma opção nos dois casos.
- Uma tarefa `read-only` não recebe as ferramentas de delegação em nenhuma CLI (ver
  [Orquestração](../guias/orquestracao.md)).

### Exceção: Claude Code só leitura com o code-index ou o ai-memory

Uma tarefa `read-only` do Claude Code que recebe o MCP do daemon sem poder delegar (preset com **Consulta o
code-index**, **Consulta o ai-memory**, servidores MCP ou ferramentas de plugin) roda com:

```sh
--permission-mode dontAsk --tools Read,Grep,Glob --strict-mcp-config \
  --allowedTools mcp__agent_vision,Read,Grep,Glob
```

O modo `plan` bloqueia as ferramentas MCP, então ela vai em `dontAsk` (nega o que não foi liberado) com só
as ferramentas de leitura e o MCP do daemon. O `--strict-mcp-config` esconde outros servidores MCP das
configurações do usuário (um `code-index` próprio teria as mesmas ferramentas com outro prefixo e seria
negado). Ver [code-index](../guias/integracoes/code-index.md) e [ai-memory](../guias/integracoes/ai-memory.md).

## Função e instruções

A função (`--role`) e as instruções (do preset e do projeto) viram um texto de sistema:

| CLI         | Como recebe                                                         |
| ----------- | ------------------------------------------------------------------- |
| Claude Code | `--append-system-prompt`                                            |
| Oh My Pi    | `--append-system-prompt=...`                                        |
| Codex       | não tem opção de texto de sistema: o texto abre o primeiro prompt    |

A função entra como "Você foi delegado pelo orquestrador agent-vision para atuar com a função: …",
seguida das instruções.

## Teto de custo por tarefa

O que ainda resta do teto de custo da tarefa (ver [Custos e limites](../conceitos/custos-e-limites.md#tetos-de-gasto))
vai como `--max-budget-usd` no Claude Code e `--max-cost` no Oh My Pi. O Codex não tem opção equivalente.

## Retomar a sessão

`av send` retoma a sessão da CLI pelo ID:

- Claude Code: `--resume <id>`.
- Codex: `exec resume … <id>`.
- Oh My Pi: `--resume=<id>`, com o novo prompt pelo stdin. Um prompt que começa com `/` vai prefixado por
  `Instrução:` para não ser tratado como comando local da CLI.

Cada turno é um processo novo; o custo exibido é a soma dos turnos.
