---
id: websocket
title: WebSocket
title_en: WebSocket
category: reference
order: 30
icon: Radio
keywords: [eventos, events]
---

# WebSocket

O daemon tem um WebSocket para o barramento (`/api/ws`), um por terminal
ou serviço para a saída do processo e um por [ditado](#ditado). As rotas HTTP estão em [API REST](api-rest.md).

Todos passam pelas mesmas checagens de `Host` e `Origin` das rotas HTTP (ver
[Segurança](../conceitos/seguranca.md)) e exigem o token mestre, de um destes jeitos:

- `Authorization: Bearer <token>` no pedido de upgrade (a CLI `av`);
- os subprotocolos `av.v1` e `av.token.<token>` no `Sec-WebSocket-Protocol`, para o navegador, que não
  deixa pôr cabeçalho num WebSocket: `new WebSocket(url, ["av.v1", "av.token." + token])`. O daemon
  responde com `av.v1` (sem isso o navegador derruba a conexão); peça sempre `av.v1`.

Sem credencial, o upgrade responde `401`.

Um [token com escopo](api-rest.md#escopos-dos-tokens) (`avt_...`) também abre o barramento, pelos mesmos
dois jeitos, se tiver o escopo `events:read`; sem ele, o upgrade responde `403`. Os WebSockets dos
terminais, dos serviços e do ditado são só do token mestre. O barramento é ao vivo e perde o que acontece com o
cliente desconectado (ver `resync` abaixo); para acompanhar tarefas sem perder nada, um sistema externo
segue o feed durável `GET /api/changes` (ver [Automação](../guias/automacao.md)).

## Barramento: `/api/ws`

`GET /api/ws` (em `crates/daemon/src/routes/ws.rs`) repassa ao cliente cada `BusMessage` do
`Manager` (`crates/core/src/model/events.rs`) como uma mensagem de texto JSON. O cliente não precisa mandar
nada: sem pedido, recebe tudo (é o que a CLI `av` faz). Pings são respondidos pelo axum.

### `watch`: eventos só das tarefas que interessam

Os `task_event` são quase todo o tráfego do barramento. Um cliente que não mostra todas as conversas
manda a lista das tarefas que acompanha:

```json
{ "kind": "watch", "tasks": ["<id>", "<id>"] }
```

A partir daí o daemon só manda os `task_event` e os `task_partial` dessas tarefas (lista vazia:
nenhum). As outras mensagens continuam chegando todas. Um cliente que não manda `watch` recebe tudo,
menos os `task_partial`. Cada `watch` substitui a lista inteira. O daemon responde com o
último `seq` gravado das tarefas que entraram na lista:

```json
{ "kind": "watching", "data": { "seqs": { "<id>": 42 } } }
```

Com isso o cliente busca o que foi gravado antes de passar a recebê-las
(`GET /api/tasks/{id}/events?after=`). O app manda a lista das tarefas com a conversa ou a atividade
recente no cache do Query e a refaz quando uma entra ou sai (`useDaemonSync` em `app/src/lib/daemon/realtime.ts`).
Um id inválido na lista é ignorado, e os outros valem.

### `presence`: se há alguém olhando

```json
{ "kind": "presence", "looking": true }
```

O app diz quando a janela passa a ser vista e usada, e quando deixa de ser (`app/src/lib/presence.ts`). Sem nenhuma conexão com `looking: true`, o daemon
[lê menos as fontes de fora](ambiente.md) (`AV_IDLE_WATCH_FACTOR`). A conexão que fecha deixa de contar. Só vale com o token mestre, e não há resposta.

Uma mensagem de texto que não seja um `watch` nem uma `presence` válida é ignorada inteira.

Cada mensagem tem `kind` e, quando há dados, `data`:

```json
{ "kind": "task_updated", "data": { "id": "…", "status": "running", "spec": { "…": "…" } } }
```

| `kind` | `data` | Quando |
| ------ | ------ | ------ |
| `task_updated` | a `Task` inteira | A tarefa mudou (status, custo, anotações, chat virou tarefa...). |
| `task_event` | um `TaskEvent` | Um evento novo no log de uma tarefa (ver [abaixo](#task_event)). |
| `task_partial` | `{task_id, seq, thinking, text}` | Resposta sendo gerada (ver [abaixo](#task_partial)). Não fica gravada. |
| `task_deleted` | o id da tarefa | A tarefa foi apagada. |
| `task_note` | `{parent, child}` | Uma subtarefa avisou quem a delegou (`notify_parent` ou `report_finding`). O cliente relê `GET /api/tasks/{id}/notes` das duas. |
| `task_watches` | `{task_id}` | As [esperas](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) de uma conversa mudaram. O cliente relê `GET /api/tasks/{id}/watches`. Um turno que abre ou acaba também as muda, e aí só vem o `task_updated`. |
| `assistant_actions` | `{task_id}` | Um pedido do assistente, de uma orquestração direta ou de um bot foi criado ou respondido. O cliente relê `GET /api/tasks/{id}/assistant/actions` e `GET /api/approvals`. O vencimento não avisa: ele aparece na leitura seguinte. Só para o token mestre. |
| `task_commands` | `{task_id}` | Um [comando executado pela conversa](../guias/app/terminais.md#executar-um-comando-da-conversa) andou: saída nova, fim, envio. No máximo a cada 80 ms. O cliente relê `GET /api/tasks/{id}/commands`. Só para o token mestre. |
| `workflows_changed` | (nenhum) | Um workflow foi criado, salvo ou apagado. Só a quem tem `workflows:read`. |
| `workflow_run_changed` | `{run, notice?}` | Uma execução de workflow andou. `notice` (`{workflow, status, detail}`) vem quando ela espera uma resposta ou acaba. Só a quem tem `workflows:read`. |
| `projects_changed` | (nenhum) | Projetos cadastrados, editados, pausados ou removidos. |
| `presets_changed` | (nenhum) | Presets criados, editados ou apagados. |
| `bots_changed` | (nenhum) | Um [bot](../guias/app/bots.md) ou um vínculo foi criado, editado ou apagado, por qualquer cliente. O cliente relê `GET /api/bots`. Só para o token mestre. |
| `limits_updated` | `AgentLimits` `{agent, account?, limits, plan?, updated_at}` | Um agent informou novos limites de uso do plano. Só a quem tem `stats:read`. |
| `panels_changed` | (nenhum) | A opção de [painéis](paineis.md) mudou. O cliente relê `GET /api/system`. Só para o token mestre. |
| `preferences_changed` | (nenhum) | As [preferências para os agents](../guias/app/delegar.md#preferências-para-os-agents) mudaram. O cliente relê `GET /api/preferences`. Só para o token mestre. |
| `app_settings_changed` | (nenhum) | As [preferências da interface ou a foto de fundo](api-rest.md#preferencias-da-interface) mudaram. O cliente relê `GET /api/app-settings`. Só para o token mestre. |
| `run_defaults_changed` | (nenhum) | Os [padrões de execução](api-rest.md#padroes-de-execucao) mudaram. O cliente relê `GET /api/run-defaults` e `GET /api/run-choice`. Só para o token mestre. |
| `subtask_limits_changed` | (nenhum) | Os [limites de subtarefas](configuracoes-do-app.md#limites-de-subtarefas) mudaram. O cliente relê `GET /api/system`. Só para o token mestre. |
| `sessions_changed` | `[{agent, id, root?}]` | Sessões locais das CLIs que ganharam conteúdo na última passada do indexador. `root` aparece numa sessão filha: é o ancestral da lista onde o uso dela soma (estatísticas e comunicação mudam lá também). Só a quem tem `stats:read`. |
| `services_changed` | (nenhum) | Configuração (criar, editar, apagar, projeto removido) ou estado de execução de um serviço. O cliente relê a lista. Só para o token mestre. |
| `work_watch_changed` | `{changes}` | A vigia dos work items leu as fontes, ou o usuário viu um item. `changes` traz só o que mudou agora; o cliente relê `GET /api/work-watch`. Só a quem tem `work_items:read`. |
| `service_suggestions_changed` | `{project_id}` | Uma preparação terminou e pode ter alterado arquivos do projeto, inclusive se falhou ou foi interrompida. O cliente atualiza as sugestões desse projeto. Só para o token mestre. |
| `job_changed` | um [job](api-rest.md#jobs) | Um job começou, andou (no máximo a cada 400 ms), recebeu pedido de cancelamento ou terminou. Vai só a quem alcança o job: os de hoje são só do token mestre. |
| `plugins_changed` | (nenhum) | Um plugin subiu, caiu, parou ou foi bloqueado (estado de execução). O cliente relê `GET /api/plugins`. Ver [Plugins](../guias/plugins.md#estados-de-execução). |
| `packages_changed` | (nenhum) | Um pacote da [loja](../guias/app/loja.md) foi instalado, atualizado ou removido. O cliente relê `GET /api/packages`. Só o token mestre recebe. |
| `resync` | `{seqs}` | O cliente ficou para trás e perdeu mensagens (ver [abaixo](#resync)). |

O app não guarda estado paralelo: as mensagens só atualizam o cache do TanStack Query
(`app/src/lib/daemon/realtime.ts`).

### `task_event`

Um `TaskEvent` é `{task_id, seq, ts}` mais os campos do evento, achatados, com o tipo em `type`:

```json
{ "task_id": "…", "seq": 12, "ts": "2026-11-27T12:00:00Z", "type": "message", "text": "Pronto." }
```

| `type` | Campos | O que é |
| ------ | ------ | ------- |
| `status` | `status`, `cancelled_by?` | Mudança de status da tarefa. Num `cancelled`, `cancelled_by` diz quem pediu: `user`, `parent` (a tarefa que delegou), `terminal` (um agent pelo `av mcp`), `workflow` ou `assistant`; ausente, ninguém pediu (a tarefa anterior falhou, o plano parou). |
| `interrupted` | | O daemon parou com a tarefa em andamento. Gravado na subida seguinte, antes do `status` `failed`. |
| `settings_changed` | `changes` | O modelo, o esforço ou a autonomia mudaram com a mensagem que vem a seguir: `[{setting, from, to}]` (`setting`: `model`, `effort` ou `autonomy`; `null`: o padrão da CLI). |
| `worktree_closed` | `state`, `commit?`, `pull?` | A worktree da tarefa foi mesclada (`merged`, com o commit) ou descartada (`discarded`). Com `pull` (`{number, url}`), ela foi encerrada porque esse pull request foi mesclado, e `commit` fica ausente. |
| `compacted` | `trigger?`, `before?`, `after?`, `duration_ms?` | A CLI resumiu a conversa para caber no contexto, com os tokens de antes e de depois (`trigger`: `manual` ou `auto`). O Claude Code informa tudo, o Oh My Pi só o tamanho anterior, o Codex só que aconteceu, e do Antigravity o agent-vision não lê esse aviso. |
| `retry` | `attempt?`, `max?`, `delay_ms?`, `reason?` | O provedor do modelo falhou e a CLI vai tentar de novo. |
| `context` | `used`, `window?` | Quanto da janela do modelo a conversa ocupa, uma vez por turno, no fim dele. |
| `user_message` | `text`, `parts?`, `origin?`, `plugin?`, `attachments?`, `from?`, `author?` | Instrução enviada ao agent: a inicial ou uma continuação. `text` é só o que foi escrito; `parts`, o que foi junto ([partes da mensagem](#partes-da-mensagem)). `origin`: quem pediu, `user`, `agent`, `workflow`, `automation`, `plugin` (com o id em `plugin`) ou `system` (o próprio agent-vision); ausente, não se sabe. `attachments` lista os arquivos anexados `{name, path, mime}`. `from`: a tarefa que delegou esta, quando foi ela que mandou. `author`: quem a escreveu, se foi o Assistente ou um bot, `{kind: "assistant" \| "bot" \| "other", task, name, approved}` (`task`: a conversa ou execução de origem; `approved`: o usuário aprovou o envio). Sem `author`, foi o usuário, um agendamento, a API ou uma versão que não gravava o autor. |
| `turn_notes` | `notes` | O que o daemon contou ao agent junto da mensagem de cima ([avisos ao agent](../guias/app/tarefa.md#avisos-ao-agent)): uma lista com `kind` `pull_merged` (`repo`, `number`, `branch`, `worktree`), `branch_changed` (`from`, `to`), `shared_folder` (`tasks: [{id, title}]`), `interrupted` (`commands`) ou `mcp_down` (`servers: [{name, error?}]`). |
| `delivery` | `items` | O daemon abriu o turno para entregar o resultado de subtarefas: `[{delivery, child, status, summary}]` (`status` nulo: apagada). Não é mensagem do usuário. |
| `cli_turn` | `summary?` | A CLI abriu um turno sozinha, sem mensagem: um comando que ela deixou em segundo plano acabou (`summary`: o aviso dele). Só na [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva); vai no lugar do `user_message`. |
| `notice` | `text` | Aviso do daemon sobre o processo da sessão viva: o turno rodou no modo por turno (e por quê), um comando em segundo plano foi encerrado, ou a CLI não aceitou a mudança de esforço. |
| `background_tasks` | `tasks` | Os comandos que a CLI deixou em segundo plano, a lista inteira a cada mudança: `[{task_id, kind?, description?}]` (`kind`: `local_bash`, `run_command`, `local_agent`...). Vazia: nenhum. Só vale com a tarefa `running`: o segundo plano segura o turno. `GET /api/tasks/{id}/background/{task_id}` mostra a saída de um, e `POST /api/tasks/{id}/background/{task_id}/stop` o encerra. Decisão 0032. |
| `permission_request` | `request_id`, `tool`, `input`, `suggestions?`, `tool_use_id?`, `description?` | O agent fez uma pergunta (`tool` é `AskUserQuestion`); a tarefa fica `running` com `waiting: "permission"`. Tarefas de antes da [ADR 0050](../contribuir/decisoes/0050-dois-niveis-de-autonomia.md) podem ter no log o pedido de outra ferramenta, com `suggestions`, o que dava para liberar junto: `{type: "add_rules", rules: [{tool, content?}], behavior: "allow" \| "deny" \| "ask"}`, `{type: "set_mode", mode: "default" \| "accept_edits"}` ou `{type: "add_directories", directories}`. A resposta vai por `POST /api/tasks/{id}/permissions/{request_id}`. `tool_use_id` liga o pedido ao `tool_call`. |
| `permission_decision` | `request_id`, `allow`, `by`, `message?`, `suggestion?` | O fim de um `permission_request`, que sempre vem. `by`: `user` (a resposta), `timeout` (sem resposta no prazo, negado), `cancelled` (a CLI desistiu: interrupção ou um hook respondeu antes; nada foi respondido) ou `shutdown` (o processo fechou). `message`: o motivo que você escreveu ao negar (só com `by: user`; o do prazo vai à CLI, não ao log); `suggestion`: o índice liberado junto. Ver [Esperando uma resposta](../conceitos/ciclo-da-tarefa.md#esperando-uma-resposta). |
| `session_started` | `session_id`, `model?`, `commands?` | A CLI abriu (ou retomou) a sessão. `commands`: os comandos de barra que o Claude Code aceita nela, sem a barra (o campo da conversa os oferece). |
| `message` | `text` | Texto do agent. |
| `thinking` | `text` | Raciocínio. |
| `tool_call` | `id?`, `name`, `input`, `script?`, `full_content?` | Chamada de ferramenta. `id` liga ao resultado; vem `null` quando a CLI não fornece ou a ação já chega concluída. `script`: o script do [Code Mode](../guias/app/terminais.md#code-mode-do-claude-code) que fez a chamada; as do mesmo script têm o mesmo valor. `full_content`: `{chars, lines}` do arquivo que a chamada escreveu inteiro, só quando a [retenção do detalhe](../guias/app/manutencao.md#encurtar-o-detalhe-das-tarefas-antigas) encurtou o conteúdo em `input`. |
| `script` | `id`, `title` | O que faz o script `id`, nas palavras do agent. Pode chegar depois das chamadas dele, e falta quando o agent não o descreveu. |
| `tool_result` | `id?`, `output`, `is_error`, `patch?` | Resultado da ferramenta (saída limitada a 4.000 caracteres). `patch`: `{added, removed, diff}`, o que uma escrita do Claude Code mudou num arquivo que já existia (diff com o mesmo limite). |
| `result` | `text?`, `is_error`, `cost_usd?`, `duration_ms?`, `tokens?`, `model?` | Fim do turno, com custo, duração e tokens quando a CLI informa. |
| `stderr` | `line` | Linha da saída de erro da CLI. |
| `raw` | `line` | Linha que o adapter não soube interpretar, preservada para debug. |
| `error` | `message` | Erro. |

Os limites do plano (`rate_limit`) não entram no log: chegam como `limits_updated`. A última nova tentativa também fica
no campo `retry` da tarefa (`{attempt?, max?, reason?, at, next_at?}`), que chega por `task_updated` e some quando o
modelo responde. Os eventos `interrupted`, `settings_changed`, `worktree_closed`, `compacted`, `retry` e `context` só
existem em turnos gravados depois da versão que os trouxe.

O mesmo formato volta em `GET /api/tasks/{id}/events`.

#### Partes da mensagem

O que foi junto de uma mensagem ou de um pedido fica em `parts`, na ordem em que o agent lê, separado do que foi escrito. O daemon
monta com elas o texto que a CLI recebe. Cada uma tem o tipo em `type`:

| `type` | Campos | O que é |
| ------ | ------ | ------- |
| `reference` | `kind`, `label`, `text`, `target?`, `url?`, `source?`, `fields?`, `lang?`, `shortened?` | O que foi citado com `@`. `kind`: `item`, `pull`, `task`, `chat`, `git`, `file`, `plugin` ou `other`. `text`: o que o agent lê. `target`: a identidade, no formato de `refs` de `POST /api/projects/{id}/context`. |
| `screen` | `kind`, `label`, `target`, `line` | A tela aberta ao escrever ao Assistente. |
| `commands` | `results` | Resultados de comandos executados pela conversa: `[{command, cwd, status, exit_code, output, truncated}]`. |
| `plan` | `profile?`, `text` | As regras do planejamento com agents. |
| `conversation` | `text` | A conversa que acompanha o pedido a um bot. |
| `answer` | `number`, `question` | O texto responde a esta pergunta do agent. |
| `notice` | `kind`, `subject` | Como mostrar um aviso do agent-vision. O texto da mensagem é o aviso inteiro. |
| `agent_note` | `from`, `body`, `report?`, `encrypted?`, `idle?` | A mensagem de outro agent que a CLI gravou num envelope. |
| `context` | `title`, `text` | Um bloco que a CLI ou o daemon juntou. |
| `plugin` | `plugin`, `name`, `title`, `text`, `url?`, `fields?` | O que um plugin mandou. |

Uma mensagem leva até 5 `reference` e 5 `plugin`. O texto de cada uma tem até 8.000 caracteres; o título, 200 (400 no `label` de uma referência); e
`fields`, até 8 `{label, value}`, com valor de até 500. Numa `reference`, `shortened` diz que o agent recebeu só o começo dela
([encurtar referências](configuracoes-do-app.md#ajudas-ao-agent)) e traz o tamanho do texto inteiro, que continua em `text`.

Um cliente que não conhece um tipo deve ignorá-lo.

### `task_partial`

Enquanto o agent escreve, o daemon publica o texto do bloco atual (resposta ou raciocínio, com
`thinking`), **acumulado**, não só o pedaço novo: perder um não estraga o próximo. `seq` é o último
evento gravado quando o pedaço saiu; o primeiro `task_event` com `seq` maior (a mensagem completa, uma
ferramenta, o fim do turno) o substitui. Num lote de linhas da CLI só sai o último pedaço. Com a sessão viva, as quatro CLIs
mandam a resposta e o raciocínio aos pedaços; no Codex, o raciocínio é o resumo. Os de subagentes do Claude Code ficam de fora.

### `resync`

Quando um cliente fica para trás no WebSocket, o daemon descarta o que ele perdeu e manda
`{"kind":"resync"}` com o último evento gravado de cada tarefa ativa (`data.seqs`). O app relê
listas e contagens e busca os eventos de conversa depois do último `seq` em cache
(`GET /api/tasks/{id}/events?after=`). Ao reconectar, usa a resposta de `watching` para saber quais
conversas em cache precisam dessa busca. Um `task_event` com o próximo `seq` entra direto. Um salto
na sequência aciona a mesma busca pelo cursor. Se ela falhar ou devolver uma sequência incompleta,
o app tenta reler a conversa inteira. As mensagens perdidas somam em `bus_lagged` de `GET /api/health` (**Atualizações
perdidas** na aba **Sistema**).

### Fim da conexão

O daemon que para a pedido (`av daemon stop`, `SIGTERM`, `POST /api/shutdown`) encerra as tarefas e os serviços e só então fecha a
conexão, com o código `1001`. Sem ele, o daemon caiu ou a conexão se perdeu. O app usa a diferença para abrir de novo, sozinho, só o
[daemon dele que caiu](../comecar/daemon-e-app.md#se-o-daemon-cair).

## Terminais e serviços

`GET /api/terminals/{id}/ws` (um terminal) e `GET /api/services/{id}/ws` (o log de um serviço) falam
o mesmo protocolo (`pipe_pty` em `crates/daemon/src/routes/terminals.rs`):

- Ao conectar, o daemon manda o log guardado numa mensagem binária e depois a saída ao vivo, também
  binária. O log guardado tem até 2 MiB; ao passar disso, o começo é descartado.
- Binário do cliente vai para o PTY (Ctrl+C é `\x03`).
- Texto é controle. O cliente manda `{"type":"resize","cols":N,"rows":N}`; o daemon avisa
  `{"type":"exit","code":N}` quando a execução acaba e fecha o socket. Conectar a uma execução que já
  acabou devolve o log guardado e o `exit` em seguida.
- Depois de um restart de serviço, o socket antigo recebe `exit`; conecte de novo para seguir a
  execução nova.
- Se o cliente ficar para trás, o socket fecha e ele reconecta pelo log guardado.

Erros antes do upgrade: 404 se o terminal não existe; 409 se o serviço ainda não rodou desde que o
daemon subiu.

```mermaid
sequenceDiagram
    participant C as Cliente
    participant D as Daemon (PTY)
    C->>D: GET /api/services/{id}/ws (upgrade)
    D-->>C: binário: log guardado (até 2 MiB)
    loop execução
        D-->>C: binário: saída ao vivo
        C->>D: binário: teclas (Ctrl+C = \x03)
        C->>D: texto: {"type":"resize","cols":120,"rows":40}
    end
    D-->>C: texto: {"type":"exit","code":0}
    D--xC: fecha
```

## Ditado

`GET /api/speech` (em `crates/daemon/src/routes/speech.rs`) leva a fala a um provedor com a capacidade [`speech`](provedores.md#fala), uma conexão por ditado.
O TinyASR roda no app e não passa por aqui.

1. O cliente abre com um texto: `{"provider": "transcricao", "model": "gpt-transcribe", "language": "pt", "project": "<id>", "branch": "main", "words": ["Cargo.toml"]}`.
   Só `provider` é obrigatório.
2. Manda o áudio em mensagens binárias: PCM de 16 bits, mono, 16 kHz, até 256 KB cada. Não precisa esperar o `ready`.
3. Manda `{"type": "finish"}` quando a fala acaba. Fechar antes do `done` cancela o ditado.

| Resposta | Quando |
| --- | --- |
| `{"type": "ready"}` | O provedor aceitou o ditado. |
| `{"type": "partial", "text"}` | O texto até aqui, nos provedores com prévia. |
| `{"type": "done", "text", "limit"}` | O texto final. `limit: true`: a gravação chegou aos 10 minutos e foi fechada pelo daemon. |
| `{"type": "error", "message"}` | Não deu, com o motivo para o usuário. |

O daemon fecha a conexão depois do `done` ou do `error`.
