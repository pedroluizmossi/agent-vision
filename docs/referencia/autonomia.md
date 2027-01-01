---
id: autonomia
title: Autonomia
title_en: Autonomy
category: advanced
order: 40
icon: ShieldCheck
keywords: [permissões, permissions]
---

# Autonomia

O que cada nível de `--autonomy` libera em cada CLI, e como a função e as instruções chegam a ela. As
opções saem de `build_invocation` em `crates/core/src/adapters/`.

Há dois níveis ([ADR 0050](../contribuir/decisoes/0050-dois-niveis-de-autonomia.md)):

- **`full`** (Total, o padrão em tudo): edita, roda comandos e usa a rede, sem sandbox nem aprovações. Vale também para
  subtarefas, revisões, bots, agendamentos e o que os terminais delegam.
- **`read-only`** (Somente leitura): lê e planeja, sem editar nem rodar comandos.

Os nomes antigos `edit` e `ask` continuam aceitos (banco, pacotes exportados, manifestos de plugin, API e `--autonomy`) e
valem `full`.

## Níveis por CLI

| CLI | `read-only` | `full` (padrão) |
| --- | --- | --- |
| Claude Code | `--permission-mode plan` (ou `dontAsk`, ver [abaixo](#exceção-claude-code-só-leitura-com-ferramentas-do-daemon)) | `--dangerously-skip-permissions` |
| Codex | `-s read-only` | `--dangerously-bypass-approvals-and-sandbox` |
| Oh My Pi | `--tools=read,grep,glob --no-extensions --approval-mode=always-ask` (com o MCP do daemon, mais `av_tools,av_call`) | `--approval-mode=yolo` |
| Antigravity | `--settings '{"permissions":{"deny":["write_file(*)","command(*)"]}}'` | `--dangerously-skip-permissions --settings '{"permissions":{},"enableTerminalSandbox":false}'` |

- No **Antigravity**, o `read-only` vai pelas regras do `--settings` (só desta execução, nunca gravadas), porque o
  `--mode plan` não bloqueia escrita no modo sem terminal (conferido na 1.5.30). Uma ação negada por regra volta ao agent
  como erro da ferramenta, e o turno continua. Isso é no modo por turno: na
  [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva), o hub do `agy` ignora o `--settings`, e as mesmas regras vão em
  cada mensagem, com as de `deny` do seu `settings.json`. Elas valem também para os subagents. Se um comando ou uma escrita
  passar, a sessão é encerrada.
- Em `full`, o agent-vision desliga a sandbox de terminal do Antigravity só na tarefa, nos dois modos. Ligada no
  `settings.json` dele, ela deixa os comandos sem rede e sem o `~/.config`, e o `gh`, por exemplo, perde o login. A sua
  configuração não muda e continua valendo quando você usa o Antigravity por fora.
- Ainda no Antigravity, com o MCP do daemon a tarefa ganha `mcp(agent_vision/*)` no `allow`: sem regra, o `agy` nega as
  ferramentas MCP no modo sem terminal. O servidor chega pela pasta `<dados>/agy-mcp` (`--add-dir`), cujo
  `.agents/mcp_config.json` abre a ponte stdio `av mcp task`; o endereço e o token da tarefa ficam só no ambiente
  (`AV_MCP_URL` e `AV_MCP_TOKEN`). Sem o `av` no `PATH` do daemon, a tarefa roda sem o MCP.
  Ao continuar a tarefa no terminal, se você ligou o `Shared Server` no `/config` do `agy`, o agent-vision passa `--no-server`: o
  servidor compartilhado não recebe esse ambiente, e as ferramentas ficariam sem o token.
- No **Codex**, ao retomar uma sessão (`exec resume`, que não aceita `-s`), a sandbox do `read-only` vai por config:
  `-c sandbox_mode="read-only"`.
- O **Claude Code** recusa o `full` quando roda como root no Linux: rode o daemon com um usuário comum.
- Uma tarefa `read-only` não recebe as ferramentas de delegação em nenhuma CLI (ver
  [Orquestração](../guias/orquestracao.md)).
- Numa [orquestração direta](../guias/app/assistente.md#orquestração-direta) quem decide é o daemon, a cada turno: `read-only` até
  você aprovar o plano, `full` depois. O que vier no envio ou na mensagem não muda isso.
- As ferramentas de fora do daemon ([conexões e skills](../guias/conexoes.md),
  plugins) e a `changes` da revisão chegam às quatro CLIs nos dois níveis: ao Oh My Pi pela extensão
  (`av_tools` e `av_call`), às outras pelo MCP do daemon. Em `read-only` o Oh My Pi carrega só essa extensão. Numa tarefa `read-only`, cada conexão entrega só as ferramentas de leitura
  ([Tarefas só leitura](../guias/conexoes.md#tarefas-só-leitura)).
- Em `full`, o Claude Code ainda pede permissão para remover um caminho crítico, como a pasta do usuário: o daemon nega na
  hora, com o motivo. As [perguntas do agent](../guias/app/tarefa.md#perguntas-do-agent) não dependem da autonomia.

### Exceção: Claude Code só leitura com ferramentas do daemon

Uma tarefa `read-only` do Claude Code que recebe o MCP do daemon sem poder delegar (preset com conexões, skills, servidores MCP antigos ou ferramentas de plugin)
roda com:

```sh
--permission-mode dontAsk --tools Read,Grep,Glob --strict-mcp-config \
  --allowedTools mcp__agent_vision,Read,Grep,Glob
```

O modo `plan` bloqueia as ferramentas MCP, então ela vai em `dontAsk` (nega o que não foi liberado) com só
as ferramentas de leitura e o MCP do daemon. O `--strict-mcp-config` esconde outros servidores MCP das
configurações do usuário (o mesmo vale para o `agent-vision` do [terminal](../guias/conexoes.md#terminal)). Ver
[ai-memory](../guias/integracoes/ai-memory.md) e
[Conexões e skills](../guias/conexoes.md).

No modo `plan` (o `read-only` sem MCP), o Claude Code 2.1.334 responde com o Sonnet mesmo com `--model haiku`: o
`system/init` diz `haiku`, mas o uso do turno sai no Sonnet.

## Função e instruções

A função (`--role`) e as instruções (do preset e do projeto) viram um texto de sistema:

| CLI         | Como recebe                                                         |
| ----------- | ------------------------------------------------------------------- |
| Claude Code | `--append-system-prompt`                                            |
| Oh My Pi    | `--append-system-prompt=...`                                        |
| Codex       | na sessão viva, `developerInstructions` ao abrir a conversa; no modo por turno, `-c developer_instructions=...` |
| Antigravity | regras em `<dados>/attachments/<id>/.agents/rules/`, uma pasta só da tarefa, passada com `--add-dir` |

Assim, os hooks que você tem na CLI recebem só o que você escreveu, e as instruções não passam por texto seu.

- **Antigravity:** o `agy` não tem opção de texto de sistema, mas põe nele as regras das pastas do workspace e as relê a cada
  mensagem (conferido com a 1.6.5). Nada é gravado no seu repositório, e os arquivos somem com a tarefa. Os subagents da CLI
  também leem essas regras. Uma conversa ramificada lê as dela e as da original, enquanto a original existir. A CLI lê até uns
  60 KB de regras somadas; do que passar disso, o agent recebe só o caminho dos arquivos.
- **Codex:** no modo por turno, instruções com mais de 24.000 bytes não cabem no argumento e abrem o primeiro prompt. Uma
  `developer_instructions` do seu `config.toml` dá lugar às da tarefa, como na sessão viva.
- Se o daemon não conseguir gravar as regras do Antigravity, elas abrem o primeiro prompt, e o log do daemon diz por quê.

A função entra como "Você foi delegado pelo orquestrador agent-vision para atuar com a função: …",
seguida das instruções.

## Retomar a sessão

`av send` retoma a sessão da CLI pelo ID:

- Claude Code: `--resume <id>`.
- Codex: `exec resume … <id>`.
- Oh My Pi: `--resume=<id>`, com o novo prompt pelo stdin. Um prompt que começa com `/` vai prefixado por
  `Instrução:` para não ser tratado como comando local da CLI. Na sessão viva, os
  [comandos do menu](../guias/app/chat.md#no-campo-da-conversa) vão como comando; em somente leitura, só `/compact`,
  `/context`, `/usage` e as skills.
- Antigravity: `--conversation <id>`, com o prompt pelo stdin numa mensagem `stream-json`
  (`{"event":"user","message":{"content":"..."}}`) e `--disable-slash-commands`. A CLI recusa imagem no stdin: os
  anexos vão pelo caminho no fim do prompt, com a pasta deles no `--add-dir`. Na sessão viva, a imagem vai na mensagem.

Isso vale para um processo novo. Nas quatro CLIs o processo fica aberto entre os turnos
([sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva)), e a mensagem seguinte vai para ele. A autonomia é fixada na
abertura: trocar de nível fecha o processo e abre outro que retoma a sessão. No Claude Code, numa
tarefa do usuário (sem pai, sem revisão, sem agenda ou repetição), a sessão viva abre também com
`--permission-prompt-tool stdio`, para as [perguntas do agent](../guias/app/tarefa.md#perguntas-do-agent). O custo exibido é a soma dos
turnos.
