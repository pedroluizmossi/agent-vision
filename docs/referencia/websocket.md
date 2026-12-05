# WebSocket

O daemon tem um WebSocket para o barramento (`/api/ws`), um para a narração do mural e um por terminal
ou serviço para a saída do processo. As rotas HTTP estão em [API REST](api-rest.md).

Todos passam pelas mesmas checagens de `Host` e `Origin` das rotas HTTP (ver
[Segurança](../conceitos/seguranca.md)) e exigem o token mestre, de um destes jeitos:

- `Authorization: Bearer <token>` no pedido de upgrade (a CLI `av`);
- os subprotocolos `av.v1` e `av.token.<token>` no `Sec-WebSocket-Protocol`, para o navegador, que não
  deixa pôr cabeçalho num WebSocket: `new WebSocket(url, ["av.v1", "av.token." + token])`. O daemon
  responde com `av.v1` (sem isso o navegador derruba a conexão); peça sempre `av.v1`.

Sem credencial, o upgrade responde `401`.

Um [token com escopo](api-rest.md#escopos-dos-tokens) (`avt_...`) também abre o barramento, pelos mesmos
dois jeitos, se tiver o escopo `events:read`; sem ele, o upgrade responde `403`. Os WebSockets dos
terminais, dos serviços e da narração são só do token mestre. O barramento é ao vivo e perde o que acontece com o
cliente desconectado (ver `resync` abaixo); para acompanhar tarefas sem perder nada, um sistema externo
segue o feed durável `GET /api/changes` (ver [Automação](../guias/automacao.md)).

## Barramento: `/api/ws`

`GET /api/ws` (em `crates/daemon/src/routes/ws.rs`) repassa ao cliente cada `BusMessage` do
`Manager` (`crates/core/src/model.rs`) como uma mensagem de texto JSON. O cliente não precisa mandar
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
recente no cache do Query e a refaz quando uma entra ou sai (`useDaemonSync` em `app/src/lib/daemon.ts`).
Uma mensagem de texto que não seja um `watch` válido é ignorada.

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
| `task_note` | `{parent, child}` | Uma subtarefa avisou quem a delegou (`notify_parent`). O cliente relê `GET /api/tasks/{id}/notes` das duas. |
| `projects_changed` | (nenhum) | Projetos cadastrados, editados, pausados ou removidos. |
| `presets_changed` | (nenhum) | Presets criados, editados ou apagados. |
| `templates_changed` | (nenhum) | Modelos de tarefa criados, editados ou apagados. |
| `limits_updated` | `AgentLimits` `{agent, account?, limits, plan?, updated_at}` | Um agent informou novos limites de uso do plano. |
| `sessions_changed` | `[{agent, id, root?}]` | Sessões locais das CLIs que ganharam conteúdo na última passada do indexador. `root` aparece numa sessão filha: é o ancestral da lista onde o uso dela soma (estatísticas e comunicação mudam lá também). |
| `services_changed` | (nenhum) | Configuração (criar, editar, apagar, projeto removido) ou estado de execução de um serviço. O cliente relê a lista. |
| `service_suggestions_changed` | `{project_id}` | Uma preparação terminou e pode ter alterado arquivos do projeto, inclusive se falhou ou foi interrompida. O cliente atualiza as sugestões desse projeto. Só para o token mestre. |
| `journal_changed` | `{target, level}` | O [diário](../guias/app/diario.md) de uma origem (`task:<id>`, `session:<agent>:<id>`, `project:<id>`) ganhou ou perdeu uma entrada do nível `level`. O cliente relê o diário dela. |
| `job_changed` | um [job](api-rest.md#jobs) | Um job começou, andou (no máximo a cada 400 ms), recebeu pedido de cancelamento ou terminou. Vai só a quem alcança o job: os de hoje são só do token mestre. |
| `plugins_changed` | (nenhum) | Um plugin subiu, caiu, parou ou foi bloqueado (estado de execução). O cliente relê `GET /api/plugins`. Ver [Plugins](../guias/plugins.md#estados-de-execução). |
| `resync` | `{seqs}` | O cliente ficou para trás e perdeu mensagens (ver [abaixo](#resync)). |

O app não guarda estado paralelo: as mensagens só atualizam o cache do TanStack Query
(`app/src/lib/daemon.ts`).

### `task_event`

Um `TaskEvent` é `{task_id, seq, ts}` mais os campos do evento, achatados, com o tipo em `type`:

```json
{ "task_id": "…", "seq": 12, "ts": "2026-11-27T12:00:00Z", "type": "message", "text": "Pronto." }
```

| `type` | Campos | O que é |
| ------ | ------ | ------- |
| `status` | `status` | Mudança de status da tarefa. |
| `user_message` | `text`, `attachments?` | Instrução enviada ao agent: a inicial ou uma continuação. `attachments` lista os arquivos anexados `{name, path, mime}`. |
| `delivery` | `items` | O daemon abriu o turno para entregar o resultado de subtarefas: `[{delivery, child, status, summary}]` (`status` nulo: apagada). Não é mensagem do usuário. |
| `cli_turn` | `summary?` | A CLI abriu um turno sozinha, sem mensagem: um comando que ela deixou em segundo plano acabou (`summary`: o aviso dele). Só na [sessão viva do Claude Code](../conceitos/ciclo-da-tarefa.md#sessão-viva-do-claude-code); vai no lugar do `user_message`. |
| `notice` | `text` | Aviso do daemon sobre o processo da sessão viva: o turno rodou no modo por turno (e por quê; numa tarefa `ask`, sem aprovação), ou um comando em segundo plano foi encerrado. |
| `background_tasks` | `tasks` | Os comandos que o Claude Code deixou em segundo plano, a lista inteira a cada mudança: `[{task_id, kind?, description?}]` (`kind`: `local_bash`, `local_agent`...). Vazia: nenhum. Só vale com a tarefa `running`: o segundo plano segura o turno. `POST /api/tasks/{id}/background/{task_id}/stop` encerra um. Decisão 0032. |
| `permission_request` | `request_id`, `tool`, `input`, `suggestions?`, `tool_use_id?`, `description?` | A CLI de uma tarefa [`ask`](autonomia.md#ask-perguntar) pede para rodar uma ferramenta; a tarefa fica `running` com `waiting: "permission"`. `suggestions` é o que dá para liberar junto, só na sessão do processo: `{type: "add_rules", rules: [{tool, content?}], behavior: "allow" \| "deny" \| "ask"}`, `{type: "set_mode", mode: "default" \| "accept_edits"}` ou `{type: "add_directories", directories}`; a resposta (`POST /api/tasks/{id}/permissions/{request_id}`) escolhe uma pelo índice. `tool_use_id` liga o pedido ao `tool_call`. |
| `permission_decision` | `request_id`, `allow`, `by`, `message?`, `suggestion?` | O fim de um `permission_request`, que sempre vem. `by`: `user` (a resposta), `timeout` (sem resposta no prazo, negado), `cancelled` (a CLI desistiu: interrupção ou um hook respondeu antes; nada foi respondido) ou `shutdown` (o processo fechou). `message`: o motivo que você escreveu ao negar (só com `by: user`; o do prazo vai à CLI, não ao log); `suggestion`: o índice liberado junto. Ver [Esperando uma aprovação](../conceitos/ciclo-da-tarefa.md#esperando-uma-aprovação). |
| `session_started` | `session_id`, `model?`, `commands?` | A CLI abriu (ou retomou) a sessão. `commands`: os comandos de barra que o Claude Code aceita nela, sem a barra (o campo da conversa os oferece). |
| `message` | `text` | Texto do agent. |
| `thinking` | `text` | Raciocínio. |
| `tool_call` | `id?`, `name`, `input` | Chamada de ferramenta. `id` liga ao resultado; vem `null` quando a CLI não fornece ou a ação já chega concluída. |
| `tool_result` | `id?`, `output`, `is_error` | Resultado da ferramenta (saída limitada a 4.000 caracteres). |
| `result` | `text?`, `is_error`, `cost_usd?`, `duration_ms?`, `tokens?`, `model?` | Fim do turno, com custo, duração e tokens quando a CLI informa. |
| `stderr` | `line` | Linha da saída de erro da CLI. |
| `raw` | `line` | Linha que o adapter não soube interpretar, preservada para debug. |
| `error` | `message` | Erro. |

Os limites do plano (`rate_limit`) não entram no log: chegam como `limits_updated`.

O mesmo formato volta em `GET /api/tasks/{id}/events`.

### `task_partial`

Enquanto o agent escreve, o daemon publica o texto do bloco atual (resposta ou raciocínio, com
`thinking`), **acumulado**, não só o pedaço novo: perder um não estraga o próximo. `seq` é o último
evento gravado quando o pedaço saiu; o primeiro `task_event` com `seq` maior (a mensagem completa, uma
ferramenta, o fim do turno) o substitui. Num lote de linhas da CLI só sai o último pedaço. Vêm do Claude
Code (`--include-partial-messages`) e do Oh My Pi (`message_update`); o Codex não manda a resposta aos
pedaços. Os de subagentes do Claude Code ficam de fora.

### `resync`

Quando um cliente fica para trás no WebSocket, o daemon descarta o que ele perdeu e manda
`{"kind":"resync"}` com o último evento gravado de cada tarefa ativa (`data.seqs`). O app relê
listas e contagens e busca os eventos de conversa depois do último `seq` em cache
(`GET /api/tasks/{id}/events?after=`). Ao reconectar, usa a resposta de `watching` para saber quais
conversas em cache precisam dessa busca. Um `task_event` com o próximo `seq` entra direto. Um salto
na sequência aciona a mesma busca pelo cursor. Se ela falhar ou devolver uma sequência incompleta,
o app tenta reler a conversa inteira. As mensagens perdidas somam em `bus_lagged` de `GET /api/health` (**Atualizações
perdidas** na aba **Sistema**).

## Narração ao vivo

`GET /api/live/narration?interval_secs=15&language=pt-BR` usa a autenticação do WebSocket do
barramento com o token mestre. O intervalo aceita 5, 15 ou 30 segundos. O idioma aceita `pt-BR` e `en`.
A conexão observa eventos novos de tarefas, chats do Vision e sessões locais dos projetos
cadastrados. O daemon reúne as novidades por
intervalo e consulta a API local configurada quando há conteúdo. Eventos antigos, raciocínio e
logs de depuração ficam fora do lote.

- `{"kind":"ready"}` indica que a conexão está pronta para acompanhar eventos.
- `{"kind":"narration","text":"…","task_id":"…","seq":42}` traz a fala e o evento que a originou.
- `{"kind":"narration","text":"…","session":{"agent":"codex","id":"…"}}` aponta para uma sessão local.
- `{"kind":"unavailable"}` indica que a narração está indisponível. O mural continua recebendo a atividade.

Quando o modelo decide ficar em silêncio, o daemon espera o próximo lote de eventos novos.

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
