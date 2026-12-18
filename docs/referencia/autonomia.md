# Autonomia

O que cada nível de `--autonomy` libera em cada CLI, e como a função e as instruções chegam a ela. As
opções saem de `build_invocation` em `crates/core/src/adapters/`.

## Níveis por CLI

| `--autonomy`    | Claude Code                      | Codex                                        | Oh My Pi                                                                 |
| --------------- | -------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------ |
| `read-only`     | `--permission-mode plan`         | `-s read-only`                               | `--tools=read,grep,glob --no-extensions --approval-mode=always-ask`: só ferramentas de leitura, extensões desativadas |
| `edit` (padrão) | `--permission-mode acceptEdits`  | `-s workspace-write`                         | `--approval-mode=write`: escrita **sem sandbox**                         |
| `ask`           | `--permission-mode default --permission-prompt-tool stdio` (só na sessão viva; ver [abaixo](#ask-perguntar)) | recusado no envio | recusado no envio |
| `full`          | `--dangerously-skip-permissions` | `--dangerously-bypass-approvals-and-sandbox` | `--approval-mode=yolo`                                                   |

No **Antigravity** (`agy`), a autonomia vai pelas regras de permissão do `--settings` (só desta execução, nunca
gravadas), porque o `--mode plan` não bloqueia escrita no modo sem terminal (conferido na 1.5.30):

| `--autonomy`    | Antigravity                                                                                 |
| --------------- | ------------------------------------------------------------------------------------------- |
| `read-only`     | `--settings '{"permissions":{"deny":["write_file(*)","command(*)"]}}'`: nega escrita e shell |
| `edit` (padrão) | `--mode accept-edits`; sem lista no preset, `deny: ["command(*)"]`; com lista, só os dela no `allow` |
| `ask`           | recusado no envio                                                                           |
| `full`          | `--dangerously-skip-permissions` (`permission_mode: always-proceed`)                        |

Com o MCP do daemon, toda autonomia ganha `mcp(agent_vision/*)` no `allow`: sem regra, o `agy` nega as ferramentas
MCP no modo sem terminal. O servidor chega pela pasta `<dados>/agy-mcp` (`--add-dir`), cujo
`.agents/mcp_config.json` abre a ponte stdio `av mcp task`; o endereço e o token da tarefa ficam só no ambiente
(`AV_MCP_URL` e `AV_MCP_TOKEN`), porque os cabeçalhos desse arquivo não expandem variáveis. Sem o `av` no `PATH` do
daemon, a tarefa roda sem o MCP.

Uma ação negada por regra `deny` volta ao agent como erro da ferramenta, e o turno continua, como no Claude Code e
no Codex: por isso o `edit` sem lista nega todo comando por regra. Uma negada sem regra (`denied_actions` no
`result`) encerra o turno ali e aparece como erro no log, mas o turno só conta como falha quando o `status` não é
`SUCCESS`. Com a lista do preset, o `edit` leva só o `allow`: não foi conferido se um `allow` mais específico
(`command(gh)`) vence o `deny` de `command(*)` (PENDENTE), então um comando fora da lista cai na negação sem regra.

- No Codex, ao retomar uma sessão (`exec resume`, que não aceita `-s`), a sandbox vai por config:
  `-c sandbox_mode="read-only"` ou `"workspace-write"`. O `full` usa a mesma opção nos dois casos.
- Uma tarefa `read-only` não recebe as ferramentas de delegação em nenhuma CLI (ver
  [Orquestração](../guias/orquestracao.md)).
- As ferramentas de fora do daemon (code-index, ai-memory, [conexões e skills](../guias/conexoes.md),
  plugins) chegam ao Claude Code e ao Codex pelo MCP do daemon em qualquer nível. O Oh My Pi as recebe pela
  extensão (`av_tools` e `av_call`) em `edit` e `full`; em `read-only` ele roda sem extensões e não recebe
  nenhuma. Numa tarefa `read-only`, cada conexão entrega só as ferramentas de leitura
  ([Tarefas só leitura](../guias/conexoes.md#tarefas-só-leitura)).

### Comandos liberados

Os comandos do preset ([Comandos liberados](../guias/presets-e-modelos.md#comandos-liberados), `commands`) só
valem em `edit` e `ask`; em `read-only` não há shell, e em `full` a CLI já roda tudo. A exceção é a revisão de
uma worktree (`review_of`), que é `read-only` mas roda os comandos do preset para conferir (testes, `git`):

- **Claude Code:** sai do `plan` (que não roda comando) e vai `--permission-mode dontAsk --tools
  Read,Grep,Glob,Bash`, com as regras dos comandos no `--allowedTools` junto de `Read,Grep,Glob` (e do
  `mcp__agent_vision`, com o MCP do daemon). As ferramentas de edição continuam fora.
- **Codex:** roda na sandbox `workspace-write` (os testes gravam `target/` e caches), com a rede da lista.

| CLI         | O que a lista faz                                                                                       |
| ----------- | ------------------------------------------------------------------------------------------------------- |
| Claude Code | `--allowedTools Bash(gh:*),Bash(az:*)` (com o MCP do daemon, na mesma lista de `mcp__agent_vision`); `*` vira `Bash` |
| Codex       | `-c sandbox_workspace_write.network_access=true`; com `az` ou `*`, também `-c sandbox_workspace_write.writable_roots=[...]`: as pastas do `config.toml` (`CODEX_HOME`) mais `~/.azure`, em caminho absoluto, porque o `-c` troca a chave inteira |
| Oh My Pi    | nada: o `--approval-mode=write` decide                                                                  |
| Antigravity | `command(gh)`, `command(az)` no `permissions.allow` do `--settings`; `*` vira `command(*)`. Na revisão, junto de `deny: ["write_file(*)"]` |

No Claude Code, `acceptEdits` não aprova comandos: conferido com a CLI 2.1.337, uma tarefa `edit` sem a lista tem
todo comando negado (`permission_denials`), a menos que a configuração do usuário o libere.

### Exceção: Claude Code só leitura com ferramentas do daemon

Uma tarefa `read-only` do Claude Code que recebe o MCP do daemon sem poder delegar (preset com integrações nativas, conexões, skills, servidores MCP antigos ou ferramentas de plugin)
roda com:

```sh
--permission-mode dontAsk --tools Read,Grep,Glob --strict-mcp-config \
  --allowedTools mcp__agent_vision,Read,Grep,Glob
```

O modo `plan` bloqueia as ferramentas MCP, então ela vai em `dontAsk` (nega o que não foi liberado) com só
as ferramentas de leitura e o MCP do daemon. O `--strict-mcp-config` esconde outros servidores MCP das
configurações do usuário (um `code-index` próprio teria as mesmas ferramentas com outro prefixo e seria
negado; o mesmo vale para o `agent-vision` do [terminal](../guias/conexoes.md#terminal)). Ver
[code-index](../guias/integracoes/code-index.md), [ai-memory](../guias/integracoes/ai-memory.md) e
[Conexões e skills](../guias/conexoes.md).

No modo `plan` (o `read-only` sem MCP), o Claude Code 2.1.334 responde com o Sonnet mesmo com `--model haiku`: o
`system/init` diz `haiku`, mas o uso do turno sai no Sonnet.

## `ask`: perguntar

O nível `ask` ([ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md#aprovação-de-ferramentas)) faz
o Claude Code perguntar antes de cada ferramenta que a configuração dele não libera sozinha (um comando do Bash, uma
escrita), e o usuário aprova ou nega na conversa (`POST /api/tasks/{id}/permissions/{request_id}`, só o token
mestre). Com a aprovação ele roda qualquer coisa, sem ela nada.

- **Só no Claude Code, na sessão viva.** O processo abre com `--permission-mode default --permission-prompt-tool
  stdio`, e cada pedido chega ao daemon como `can_use_tool`. Codex e Oh My Pi com `ask`, ou o daemon com
  `AV_LIVE_SESSIONS=0`: o envio é recusado com o motivo.
- **Só onde alguém responde:** a tarefa do usuário sem pai. Escolhido pelo usuário numa tarefa agendada (`--at`) ou
  repetida, o envio é recusado; numa subtarefa, pela conversa, também. O que chega a uma subtarefa, a uma revisão ou
  a uma tarefa delegada por um terminal sem escolha do usuário (pedido no `delegate`, herdado do pai, do preset ou
  do reenvio de uma subtarefa) vira `edit`. Na comparação com o pai, `ask` conta como `edit`: a subtarefa de uma
  tarefa `ask` vai até `edit`.
- **No teto dos terminais** ([ADR 0020](../contribuir/decisoes/0020-delegacao-pelas-sessoes-do-terminal.md)) `ask`
  conta como `full` e não pode ser o teto.
- As ferramentas de orquestração (`mcp__agent_vision`) continuam liberadas por `--allowedTools`, sem pergunta
  ([ADR 0007](../contribuir/decisoes/0007-orquestracao-por-mcp-e-nao-acp.md)).
- **Turno sem a sessão viva** (todas ocupadas, ou o `initialize` recusado): roda no modo por turno com
  `--permission-mode default`, sem `--permission-prompt-tool`. Ninguém pergunta: a CLI nega o que não está
  liberado, e o log da tarefa ganha um aviso (`notice`).
- **"Permitir sempre" vale só para a sessão do processo:** a sugestão escolhida volta à CLI com destino `session`,
  e nada é gravado em `.claude/settings*.json` da pasta da tarefa. Quando o processo fecha (ociosidade, reabertura),
  a regra vai junto, e o Claude Code volta a perguntar.
- **O pedido tem prazo:** sem resposta em `AV_PERMISSION_TIMEOUT_SECS` (padrão 30 min), a ferramenta é negada com
  "sem resposta do usuário". O tempo máximo da tarefa (`--timeout`) não corre enquanto ela espera.
- Uma tarefa `full` também recebe pedidos (a remoção de um caminho crítico, como a pasta do usuário): eles são
  negados na hora, com o motivo, como em toda autonomia que não é `ask`.

A espera e os eventos estão em [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#esperando-uma-aprovação); o que
você vê e responde no app, em [Aprovar ferramentas](../guias/app/tarefa.md#aprovar-ferramentas). No app o nível se
chama **Perguntar**, e onde ele não vale a opção aparece desabilitada, com o motivo.

## Função e instruções

A função (`--role`) e as instruções (do preset e do projeto) viram um texto de sistema:

| CLI         | Como recebe                                                         |
| ----------- | ------------------------------------------------------------------- |
| Claude Code | `--append-system-prompt`                                            |
| Oh My Pi    | `--append-system-prompt=...`                                        |
| Codex       | não tem opção de texto de sistema: o texto abre o primeiro prompt    |
| Antigravity | também não tem: o texto abre o primeiro prompt, como no Codex        |

A função entra como "Você foi delegado pelo orquestrador agent-vision para atuar com a função: …",
seguida das instruções.

## Teto de custo por tarefa

O que ainda resta do teto de custo da tarefa (ver [Custos e limites](../conceitos/custos-e-limites.md#tetos-de-gasto))
vai como `--max-budget-usd` no Claude Code e `--max-cost` no Oh My Pi. O Codex e o Antigravity não têm opção
equivalente.

## Retomar a sessão

`av send` retoma a sessão da CLI pelo ID:

- Claude Code: `--resume <id>`.
- Codex: `exec resume … <id>`.
- Oh My Pi: `--resume=<id>`, com o novo prompt pelo stdin. Um prompt que começa com `/` vai prefixado por
  `Instrução:` para não ser tratado como comando local da CLI.
- Antigravity: `--conversation <id>`, com o prompt pelo stdin numa mensagem `stream-json`
  (`{"event":"user","message":{"content":"..."}}`) e `--disable-slash-commands`. A CLI recusa imagem no stdin: os
  anexos vão pelo caminho no fim do prompt, com a pasta deles no `--add-dir`.

No Codex, no Oh My Pi e no Antigravity, cada turno é um processo novo. No Claude Code, o processo fica aberto entre os turnos
([sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva-do-claude-code)): a autonomia vai nos argumentos da abertura;
trocar só o modo de permissão (por exemplo de `edit` para `read_only` sem MCP) vale por controle, sem reabrir, e a
troca que muda as ferramentas (`full`, ou só leitura com MCP) fecha o processo e abre outro com `--resume`. Numa
tarefa do usuário (sem pai, sem revisão, sem agenda ou repetição), a sessão viva abre também com
`--permission-prompt-tool stdio`, para as [perguntas do agent](../guias/app/tarefa.md#perguntas-do-agent); fora do
`ask`, o daemon nega na hora o que a autonomia não libera, como no modo por turno. O custo exibido é a soma dos
turnos.
