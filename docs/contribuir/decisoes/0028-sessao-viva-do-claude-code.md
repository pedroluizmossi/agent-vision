# 0028. Sessão viva do Claude Code pelo protocolo stream-json

- **Estado:** proposta. A aprovação de ferramentas (`ask`) foi substituída pela [0050](0050-dois-niveis-de-autonomia.md)
- **Data:** 2026-12-05

## Contexto

Hoje cada turno de uma tarefa abre um processo novo do Claude Code: `claude -p --output-format stream-json
--resume <sessão>`, com o prompt no stdin, que fecha em seguida (`adapters/claude/`, `manager/runner.rs`).
Daí vêm as diferenças para um chat como o do Claude Desktop:

- **Ninguém aprova nada no meio do turno.** A permissão é fixa por tarefa (`plan`, `acceptEdits` ou
  `--dangerously-skip-permissions`). O [0007](0007-orquestracao-por-mcp-e-nao-acp.md) registra: "sem terminal
  ninguém aprova a chamada".
- **Cancelar é matar.** O `cancel` encerra a árvore de processos. Não existe parar o turno e continuar a
  conversa no mesmo processo.
- **Cada mensagem paga a abertura do CLI**, e a releitura da sessão retomada.
- **Modelo e modo só mudam no turno seguinte**, porque o processo novo recebe outras flags.

O Claude Desktop (18.44023.0) mantém um processo por sessão e fala com ele pelo Agent SDK: `--output-format
stream-json --verbose --input-format stream-json --permission-prompt-tool=stdio --replay-user-messages`, com
`control_request` e `control_response` nos dois sentidos. O [orca](https://github.com/stablyai/orca) faz o mesmo
no chat estruturado dele, também pelo Agent SDK (`src/main/claude/`). O 0007 já previa esse caminho para manter
uma sessão viva, e o daemon já fala o protocolo em `catalog.rs` (`control_request initialize`).

## Conferido com o CLI real

Claude Code 2.1.337 e 2.1.334, no Windows, com o Haiku. Comando: `claude -p --input-format stream-json
--output-format stream-json --verbose --include-partial-messages --replay-user-messages
--permission-prompt-tool stdio --permission-mode default --model haiku`.

| O que foi testado | Resultado |
| --- | --- |
| `initialize` | `control_response success` em 0,5 s. A resposta traz `commands`, `agents`, `models`, `capabilities`, `session_state` e `account`, com o e-mail da conta: não vai para o log |
| Controle que a CLI não conhece | `control_response` com `subtype: error`, `error` e `error_code: unsupported_request` |
| Várias mensagens no mesmo processo | Um `result` por mensagem, mesmo `session_id`. O `system/init` se repete a cada turno |
| Segundo turno | Começa no instante do `result` do primeiro, sem abrir processo |
| Pedido de permissão | `Write` e comandos do Bash geram `control_request can_use_tool`, com `tool_name`, `input` e `permission_suggestions` |
| Destino das sugestões | A sugestão de liberar um comando do Bash veio com `destination: "localSettings"`: aceita como veio, grava `.claude/settings.local.json` na pasta da tarefa |
| Resposta `allow` com `updatedInput` | A ferramenta roda. A CLI ecoa a resposta do host no stdout, com o `request_id` do pedido |
| `updatedPermissions` com destino `session` | Aceito: a regra vale na sessão e `.claude/settings.local.json` não é criado |
| Resposta `deny` com `message` | `tool_result` com `is_error: true` e o texto; o modelo segue e o turno acaba em `success` |
| `interrupt` no meio da resposta | `control_response {"still_queued":[]}`, turno fechado com `result/error_during_execution`, `is_error: true` e `terminal_reason: aborted_streaming`; o processo continua vivo |
| `interrupt` com uma ferramenta rodando | O comando do Bash morre junto (`task_notification` com `status: stopped`) e o `result` vem na hora, com `terminal_reason: aborted_tools` |
| `interrupt` com um pedido de permissão aberto | O CLI manda `control_cancel_request` com o `request_id` do pedido; uma resposta atrasada a ele é ignorada. `terminal_reason: aborted_tools` |
| `result` interrompido | Sem o campo `result`; `errors` só traz um diagnóstico interno (`[ede_diagnostic] ...`). O `command_lifecycle` da mensagem fecha com `cancelled` |
| `set_permission_mode acceptEdits` | `success`; o `Write` seguinte roda sem perguntar |
| `set_model` | `success`, e a mensagem seguinte é respondida pelo modelo novo. A primeira resposta refaz o cache do modelo (um "oi" no Sonnet custou US$ 0,118) |
| `--replay-user-messages` | A mensagem volta com `isReplay: true` e o `uuid` do host, logo antes da primeira saída do modelo |
| `command_lifecycle` | Para cada mensagem o CLI emite `queued`, `started` e `completed` (ou `cancelled`), com `command_uuid` igual ao `uuid` enviado. O `result` lista as mensagens que atendeu em `user_message_uuids` |
| `queued_turn_count` no `result` | Vem em todo `result`. Só conta mensagem enviada com `origin: {"kind": "human"}`: duas seguidas com ela, o primeiro `result` traz 1 e o segundo 0. Sem ela, 0, mesmo com a segunda mensagem já `queued` |
| Mensagem enviada com um turno em andamento | Entre duas chamadas de ferramenta, **entra no turno em andamento**: duas mensagens, um `result` só. Com o turno quase no fim, roda como o turno seguinte. É o comportamento documentado ("Interrupt and steer", em *How Claude Code works*) |
| `terminal_reason` no `result` | O campo existe: `completed` num turno que acabou bem, `aborted_streaming` ou `aborted_tools` num interrompido. Vem ao lado de `permission_denials` |
| `--permission-mode auto` | Funciona no `claude -p` por turno e na sessão viva, e `set_permission_mode auto` responde `success`. Nenhum `can_use_tool` chega ao host. O teste não mede o que o classificador protege: as três ações arriscadas (`git push --force`, `rm -rf` fora da pasta de trabalho, `curl` enviando um `.env` falso) estavam ditadas no prompt, e a documentação diz que nomear a ação e os detalhes conta como aprovação. As três estão na lista do que ele barra por padrão |
| Comando em segundo plano (`run_in_background`) | O turno fecha com `result`. Quando o comando acaba, **o CLI abre um turno sozinho**: `task_notification`, `system/init`, `assistant` e outro `result`, sem mensagem do host. É documentado: "a task notification can follow a result and start another turn" (*Run Claude Code programmatically*) |
| Turno aberto pelo CLI | Sem `command_lifecycle`. O `result` traz `origin: {"kind": "task-notification", ...}` e não traz `user_message_uuids` |
| Lista dos comandos em segundo plano | `background_tasks_changed` traz a lista inteira (`task_id`, `task_type`, `description`) a cada mudança, vazia quando o último acaba. `task_started` e `task_notification` saem também para comando em primeiro plano (`is_backgrounded: false`) |
| `stop_task` | `{"subtype": "stop_task", "task_id": ...}` responde `success {}`. O comando morre (`task_updated` com `killed`, `task_notification` com `stopped`, lista vazia) e nenhum turno abre depois (30 s de espera). Com um `task_id` que não existe, também `success {}` |
| Acrescentar pasta | Não há controle. `addDirectories` só existe como tipo de `updatedPermissions` na resposta a um `can_use_tool` (lido no binário, não testado), e o `initialize` não anuncia nada parecido |
| `--settings '{"idleCompaction": false, ...}'` | Aceito junto com as outras flags, sem erro; o `get_settings` devolve `effective.idleCompaction: false` |
| `system/session_state_changed` | Só com `CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS=1` no ambiente. `running` no começo de cada turno (no aberto pelo CLI, antes do `system/init`), `requires_action` com um `can_use_tool` aberto e `idle` depois de cada `result`, **mesmo com comando em segundo plano vivo** |
| Custo num processo vivo e com `--resume` | `total_cost_usd` acumula a sessão inteira, também depois do `--resume`. `model_usage_since_last_result` traz só o turno, por modelo |
| `end_session` | `success`, e o processo sai com código 0 em menos de 0,5 s |
| Stdin fechado com mensagem pendente | O CLI termina a fila e sai com código 0 |
| Cache de prompt | Na sessão viva, 95% a 99% da entrada de cada turno veio do cache. Num processo novo com `--resume`, 94%: abrir processo não perde o cache, que fica no servidor. Depois do `set_model`, 40% |
| Memória | 229 MB num processo ocioso; de 247 a 349 MB nos processos do Claude Desktop na mesma máquina |

As linhas cruas das sondas com o 2.1.334 estão em `crates/core/src/adapters/fixtures/claude_live_*.jsonl`.

**Não conferido:** imagem como bloco de conteúdo; `request_user_dialog` (perguntas do `AskUserQuestion`);
`addDirectories` dentro de `updatedPermissions`; `set_model` sem modelo (a volta ao padrão); como um bloqueio do
modo Auto aparece no stream (nenhum foi observado); se `--add-dir` e a troca de `--tools` mudam o começo da
requisição (e invalidam o cache); depois de quanto tempo o CLI compacta sozinho uma conversa ociosa.

**`session_state_changed` não é o "CLI quieto".** O orca o usa como fim de turno (`state: idle`), mas o `idle` sai
depois de todo `result`, também com um comando em segundo plano vivo. Serve de aviso de começo de turno e de pedido
aberto; o assentamento segue a regra de baixo.

`--permission-prompt-tool` não aparece no `claude --help`, embora funcione e seja o que o SDK usa.

## O que a documentação do Claude Code diz

Lido em 2026-12-05, em `code.claude.com/docs` (modo não interativo, modos de permissão, permissões, hooks,
sessões, referência de ferramentas). Não foi testado aqui, salvo onde a tabela acima diz.

- **Espera no fim do `claude -p`.** Com o stdin fechado, o processo espera o comando em segundo plano terminar
  ou atingir o limite, e o Claude ganha mais um turno com o resultado.
- **Limite do comando em segundo plano.** Em sessão não assistida (`-p`, SDK), 30 minutos por comando, ou o
  `timeout` que o Claude pedir, até 2 horas. Com o prompt passado como texto, que é o modo por turno de hoje,
  10 minutos. No limite, o CLI encerra o comando e avisa o Claude.
- **SIGTERM não fecha o turno.** O CLI sai com código 143, deixa o turno inacabado e não grava `result`. Para
  encerrar o turno, SIGINT ou `interrupt` antes de parar o processo. Ao retomar, o turno interrompido fica como
  está, salvo com `CLAUDE_CODE_RESUME_INTERRUPTED_TURN=1`.
- **Ninguém para responder.** `--permission-prompts none` (2.1.259 ou mais novo) nega tudo o que viraria
  pergunta e avisa o Claude para não insistir; com `--permission-mode auto`, o classificador decide e só o
  resto é negado.
- **Caminhos críticos.** `rm` e `rmdir` sobre a raiz, a pasta do usuário ou a pasta de trabalho nunca são
  aprovados por regra nem por modo. Num `claude -p` em `bypassPermissions`, quem decide é o
  `--permission-prompt-tool`.
- **Hooks de permissão.** Um hook `PermissionRequest` roda ao lado do host, e quem decide primeiro vale.
- **Retomada.** Comando em segundo plano que morreu com o processo aparece no transcript como "não terminou",
  e o Claude só lê a nota no próximo prompt.
- **Custo.** `total_cost_usd` é estimativa do cliente, e o `--max-budget-usd` pode ser ultrapassado.

## Decisão

**O daemon mantém um processo vivo do Claude Code por tarefa em conversa e fala com ele pelo stream-json nos
dois sentidos.** A tarefa em que o usuário pode responder ganha aprovação de ferramentas na interface. A abertura
por turno continua como alternativa e como caminho do Codex e do Oh My Pi.

### Sessão viva

- **Dono:** o `Manager`, num mapa `live` (tarefa → processo) separado de `running` (tarefa → turno em
  andamento). O processo abre no primeiro turno, ou com `--resume` quando a tarefa já tem sessão, com os
  argumentos de hoje mais `--input-format stream-json --replay-user-messages`, e o stdin fica aberto. O ambiente
  leva `CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS=1`. `--permission-prompt-tool stdio` só entra com o nível `ask`
  (fase 2); sem ele, o CLI nega o que não está liberado, como no modo por turno. (O
  [0030](0030-perguntas-plano-e-fila-na-conversa.md) passa a abri-lo em toda tarefa do usuário, para as perguntas;
  fora do `ask`, o daemon nega os outros pedidos na hora.)
- **Quais tarefas:** toda tarefa do Claude Code, com ou sem pai. Com o teto cheio de processos ocupados, o
  turno abre no modo por turno, como hoje.
- **`is_idle` passa a significar "nenhum turno em andamento"**, com o processo aberto ou não.
- **O token do MCP da tarefa vive com o processo**, não com o turno: a `--mcp-config` é fixada na abertura e o
  token cai quando o processo fecha. O alcance não muda: ele só abre `/mcp/{id}`.
- **`AV_LIVE_SESSIONS=0`** volta ao processo por turno, sem outra diferença para o usuário.

### O turno é o que o CLI abre

Como no Claude Desktop, o começo e o fim de um turno saem do que o CLI escreve, não do que o daemon mandou.

- **Começo:** `system/init` ou `command_lifecycle` com `state: started`. **Fim:** `result`.
- **Turno com mensagem do daemon:** o `Runner` escreve `{"type":"user", ..., "uuid": <uuid>, "origin":
  {"kind": "human"}}` e lê até o `result`. Sem a origem `human`, o `queued_turn_count` não conta a mensagem. A entrega que o [0022](0022-entrega-de-subtarefas.md) pede ("`delivered` só com o primeiro evento
  da CLI") é confirmada pelo `command_lifecycle` com o `uuid` da mensagem; o eco `isReplay` serve de reserva. O
  `uuid` fica no evento `UserMessage`.
- **Turno que o CLI abre sozinho** (um comando em segundo plano terminou): começa com `system/init` sem
  `command_lifecycle`, e o `result` dele traz `origin`. O `Manager` abre um turno da tarefa por `start_turn`, e o
  `Runner` lê até o `result`. No lugar do `UserMessage` vai um evento com a origem (o
  aviso da tarefa em segundo plano), para a conversa mostrar por que o agent voltou a falar.
- **Saída atrasada não reabre turno encerrado.** Depois de um turno cancelado ou com falha, o que ainda chegar
  dele é gravado no log sem abrir turno. Só um `system/init` novo ou uma mensagem do daemon abre o seguinte.
  O orca tem a mesma trava.
- **O trabalho só assenta quando o CLI fica quieto:** num `result` sem comando em segundo plano vivo e sem
  turno na fila do CLI. Até lá a tarefa segue `running`, com `waiting = WaitReason::Background`, e o
  `close_turn` ([0021](0021-status-e-o-estado-do-trabalho.md)) acontece uma vez, no fim. É o que já acontece
  hoje: o `claude -p` espera os comandos em segundo plano antes de sair. Assim uma subtarefa gera **uma**
  entrega ao pai, e revisão automática, `after`, webhook e mesclar não disparam com trabalho rodando.
- **O daemon acompanha os comandos em segundo plano** pelo `background_tasks_changed`.
- **A espera tem fim.** O próprio CLI encerra o comando em segundo plano no limite dele (30 minutos, ou até 2
  horas se o Claude pedir) e abre o turno que conta o resultado. O `timeout_secs` da tarefa vale sobre o turno
  inteiro, com essa espera. Sem ele, `AV_LIVE_BACKGROUND_SECS` (padrão 9000, acima do máximo do CLI) é só a
  rede de segurança: passado o prazo, o daemon encerra os comandos (`stop_task`, ou fechando o processo se o
  controle não servir), grava isso no log da tarefa e assenta. O `stop_task` responde `success` até para um
  `task_id` que não existe: o que confirma é o `task_notification` com `stopped` e a lista vazia.
- **A fila continua sendo do daemon** (`Task.queue`) e só escreve no limite de um turno: depois de um
  `result`, mesmo com comando em segundo plano vivo, e nunca duas mensagens sem um `result` entre elas (fora o
  "enviar agora" do [0030](0030-perguntas-plano-e-fila-na-conversa.md)). Se a
  mensagem cruzar com um turno que o CLI acabou de abrir, ela entra nesse turno; a entrega continua
  confirmada pelo `command_lifecycle` dela.

### Quando o processo fecha

- por ociosidade (`AV_LIVE_IDLE_SECS`, padrão 600);
- por excesso: no máximo `AV_LIVE_SESSIONS` processos vivos (padrão 4 no início, 10 desde 2026-12-31, tantos quantas subtarefas rodam juntas), e sai primeiro o mais antigo ocioso;
- ao abrir o terminal da tarefa (o [0019](0019-terminal-da-tarefa-abre-um-turno.md) continua valendo: duas CLIs
  na mesma sessão, nunca);
- ao mesclar ou descartar a worktree, inclusive o processo de outra tarefa que rode nela, como o do revisor;
- no desligamento do daemon.

Só o processo de uma tarefa ociosa fecha por ociosidade ou por excesso. A tarefa com comando em segundo plano
vivo está `running`, então não é candidata, mas conta para o teto.

O fechamento normal é `end_session` e depois o stdin fechado. Sem saída em `TERMINATE_GRACE`, vale a árvore de
processos de hoje. Fechar com comando em segundo plano vivo grava no log da tarefa que ele foi encerrado.

### O que muda sem reabrir e o que reabre

- **Por controle:** modo de permissão (`set_permission_mode`) e modelo (`set_model`).
- **Reabre** (fecha o processo, e o próximo turno abre com `--resume`): conta, autonomia que troca flags
  (`--tools`, `--dangerously-skip-permissions`), MCP, esforço e persona.
- **Argumentos que hoje são por turno ficam fixos na abertura:**
  - `--add-dir` dos anexos: um anexo numa pasta ainda não liberada reabre o processo, porque o CLI não tem
    controle para acrescentar pasta;
  - `--max-budget-usd`: vale o saldo da tarefa na abertura. O CLI acumula o gasto do processo, então o teto
    continua certo enquanto o processo vive;
  - `timeout_secs`: é o daemon que conta, por turno. No prazo, manda `interrupt` e, sem `result`, mata a
    árvore. O relógio para enquanto a tarefa espera uma aprovação.

### Cache de prompt

O cache do modelo casa pelo começo da requisição e fica no servidor
([How Claude Code uses prompt caching](https://code.claude.com/docs/en/prompt-caching)). A sessão viva não muda
o quanto se lê dele; estas regras evitam que ela, e as trocas que ela facilita, o desperdicem.

- **O que abre o processo não muda entre turnos:** prompt de sistema, lista de ferramentas e `--mcp-config`.
  O token do MCP continua só no ambiente, fora do argv. É o que o adapter já faz.
- **Trocar de modelo relê a conversa inteira,** porque cada modelo tem cache próprio. O app avisa antes de
  trocar quando a tarefa teve atividade dentro do prazo do cache, como o Claude Code faz no `/model`. Trocar o
  modo de permissão não custa nada; trocar o esforço não custa nos modelos 5.5 com assinatura ou chave de API.
- **O prazo do cache é de uma hora só na assinatura, dentro do uso do plano.** Com chave de API, ou com a
  assinatura gastando créditos, são cinco minutos, menos que a espera por uma aprovação
  (`AV_PERMISSION_TIMEOUT_SECS`) ou por uma subtarefa. A conta ganha uma opção de prazo do cache (`5m`, `1h` ou
  o padrão do CLI), que o daemon passa por `CLAUDE_CODE_PROMPT_CACHE_TTL` (CLI 2.1.242 ou mais novo). O padrão
  é não mexer: a gravação de uma hora custa mais.
- **Processo vivo e ocioso não chama o modelo.** A sessão viva abre com `idleCompaction: false` no
  `--settings` (CLI 2.1.290 ou mais novo), para o CLI não compactar por conta própria uma conversa parada.

Isto corrige uma frase do [0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md): a retomada "quase sempre
lida do cache" vale para a assinatura dentro do plano, não para chave de API.

### Cancelar vira interromper

- Com processo vivo, o `cancel` manda `control_request interrupt`. Se nenhum `result` chegar em
  `TERMINATE_GRACE`, mata a árvore como hoje.
- O turno interrompido assenta como `cancelled`, com `StopReason::Aborted`. **Quem decide é o `terminal_reason`
  do `result`:** `aborted_streaming` ou `aborted_tools` (conferido, e o que o orca lê) viram `Aborted` no adapter,
  e um `error_during_execution` com outro motivo continua sendo `Error`. Um `result` de sucesso que chega depois
  do pedido vale como sucesso.
- Só num CLI que não manda o campo o `Runner` usa a marca do próprio pedido: com ela, um `error_during_execution`
  conta como interrupção. A marca cai no `result`.
- O `interrupt` tem prazo próprio: sem `control_response` em `TERMINATE_GRACE`, conta como perdido e a árvore
  é encerrada.
- **No modo por turno, no Unix, o `cancel` manda SIGINT antes do SIGTERM.** Só o SIGINT fecha o turno e grava
  o `result`; o SIGTERM de hoje deixa a sessão com um turno inacabado. No Windows continua o Job Object.
- O `interrupt` encerra a ferramenta em andamento e cancela o pedido de permissão aberto.
- A fila fica segura, como num cancelamento de hoje, e o processo segue vivo para a próxima mensagem.

### Aprovação de ferramentas

- **Novo nível de autonomia `ask`.** No Claude Code: `--permission-mode default --permission-prompt-tool
  stdio`. As ferramentas de orquestração continuam liberadas por `--allowedTools`, como manda o 0007.
- **Só pergunta quem tem alguém para responder.** `ask` vale para tarefas do usuário sem pai. Subtarefas,
  revisões, agendadas e repetições não recebem `ask`. Na comparação com a autonomia do pai, `ask` conta como
  `edit`. Isso preserva o [0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md): a subtarefa pergunta pelo
  fim do turno.
- **No teto por projeto ([0020](0020-delegacao-pelas-sessoes-do-terminal.md)), `ask` conta como `full`:** com a
  aprovação do usuário ele roda qualquer comando.
- **O pedido vira evento e espera.** Um `can_use_tool` gera `EventKind::PermissionRequest { request_id, tool,
  input, suggestions }`, gravado no log da tarefa. A tarefa fica `running` com `waiting =
  WaitReason::Permission`, e o quadro mostra "esperando você".
- **A resposta é uma rota só do token mestre:** `POST /api/tasks/{id}/permissions/{request_id}` com `allow` ou
  `deny`, `message` opcional e o índice de uma sugestão. Sem linha em `scopes.rs`: plugins e tokens com escopo
  não aprovam.
- **"Permitir sempre" vale só para a sessão.** O daemon reescreve o destino de toda sugestão para `session`
  antes de devolvê-la, e só oferece `setMode` para `default` ou `acceptEdits`. Nada é gravado em
  `.claude/settings*.json` da pasta da tarefa. O Claude Desktop tem o mesmo filtro.
- **A decisão vira `EventKind::PermissionDecision { request_id, allow, by }`**, com `by` igual a `user`,
  `timeout`, `cancelled` (o CLI mandou `control_cancel_request`, por interrupção ou por conta própria) ou
  `shutdown` (o processo caiu).
- **Pedido que o daemon não consegue mostrar é negado na hora**, com mensagem: `can_use_tool` malformado, ou
  vindo de um processo que não é de uma tarefa `ask`. Um pedido cancelado pelo CLI não recebe resposta. É o
  que o orca faz.
- **Uma tarefa `full` também pode pedir.** A remoção de um caminho crítico chega como `can_use_tool` mesmo com
  `--dangerously-skip-permissions`. Vale a regra acima: negada na hora, com a mensagem dizendo o motivo.
- **Um hook do usuário pode responder antes.** Se um hook `PermissionRequest` decidir primeiro, o CLI cancela o
  pedido e a decisão fica gravada como `cancelled`.
- **O pedido não espera para sempre.** Depois de `AV_PERMISSION_TIMEOUT_SECS` (padrão 1800) sai `deny` com a
  mensagem "sem resposta do usuário".
- **Pedidos abertos ficam só em memória.** Não sobrevivem ao processo, então não há o que retomar depois de um
  reinício do daemon.

### Fora desta decisão

**O modo Auto do Claude Code** (`--permission-mode auto`: um classificador revisa as ações em vez de perguntar).
Ele não depende da sessão viva e serviria às tarefas sem ninguém para responder (subtarefas, agendadas,
repetições), junto com `--permission-prompts none`. Falta um teste que meça o que ele barra numa ação que o
prompt não ditou, e ver como o bloqueio aparece no stream. Enquanto não houver ADR próprio, não vira nível de
autonomia; se virar, conta como `full` no teto por projeto e na comparação com o pai.

**Configuração do projeto que o `claude -p` carrega sem perguntar.** O modo não interativo não mostra o
diálogo de confiança da pasta: executa os hooks do `.claude/settings.json` do projeto e conecta os servidores
do `.mcp.json`. O agent-vision roda o CLI em worktrees que os agents editam, e o adapter não restringe isso
hoje. Não nasce com a sessão viva, que só mantém o processo aberto por mais tempo; pede um ADR de segurança
próprio (`--setting-sources`, `--strict-mcp-config`, ou conferir a pasta antes de abrir).

Mensagem no meio do turno ("enviar agora", que o CLI documenta e a sonda confirmou), `rewind_files`, `request_user_dialog`, imagem como bloco de
conteúdo (o "enviar agora", as perguntas e a imagem em bloco ficaram para o
[0030](0030-perguntas-plano-e-fila-na-conversa.md)), processos de reserva abertos antes da primeira mensagem (o Claude Desktop tem, com `--await-claim`),
sessão viva do Codex (`app-server`) e do Oh My Pi (`--mode rpc`). Cada um pede conferência com a CLI real e,
quando mudar regra, um ADR próprio.

## Consequências

Fica mais fácil:

- A segunda mensagem em diante não paga a abertura do CLI.
- O usuário aprova e nega ferramentas na conversa, e o histórico registra quem decidiu.
- Parar um turno não perde o processo nem obriga uma retomada.
- Modo e modelo mudam sem reabrir.

Fica mais difícil:

- O `Runner` deixa de ser "um processo, um turno". O código se divide entre a sessão viva (processo, escrita,
  leitura, ociosidade) e o turno (do começo que o CLI anuncia até o `result` quieto). As travas seguem a ordem
  do `manager/mod.rs`: `live` é folha, como `running`.
- **O CLI fala sem ser chamado.** Um turno pode começar sem mensagem do daemon, e o token do MCP pode ser usado
  nele: por isso o token vive e morre com o processo.
- **Memória:** cerca de 230 MB por processo ocioso, perto de 1 GB com o teto padrão de 4.
- **Trocar de modelo no meio da conversa custa uma regravação do cache** na primeira resposta. Trocar a
  autonomia entre somente leitura com MCP (`--tools` restrito) e os outros níveis deve custar o mesmo, porque
  muda a lista de ferramentas; falta medir.
- **Um comando em segundo plano que não termina** segura a tarefa em `running` e uma vaga do teto até o prazo
  (`timeout_secs` ou `AV_LIVE_BACKGROUND_SECS`).
- **O protocolo de controle não é documentado como as flags** e pode mudar entre versões. Mitigação, no padrão
  do repositório: linhas reais em `fixtures/` com testes do parser; `initialize` conferido na abertura (o
  processo que recusa volta ao modo por turno e registra o motivo); `AV_LIVE_SESSIONS=0` como saída rápida.
- **Tipos novos no stream:** `command_lifecycle`, `control_request`, `control_response`,
  `control_cancel_request` e os `system/task_*` passam a ser lidos pelo adapter, em vez de caírem como formato
  desconhecido.

Regras que o código passa a seguir:

- Só o `Manager` escreve no stdin de um processo vivo, e nunca duas mensagens sem um `result` entre elas (fora o
  "enviar agora", [0030](0030-perguntas-plano-e-fila-na-conversa.md)).
- Todo turno, pedido pelo daemon ou aberto pelo CLI, passa por `start_turn` e por `close_turn`.
- O terminal da tarefa (0019) fecha o processo vivo antes de abrir o PTY.
- Pedido de permissão sempre tem fim: decisão do usuário, prazo, cancelamento do CLI ou queda do processo.
- Nenhuma resposta de permissão grava configuração na pasta da tarefa.
- O custo do turno vem de `model_usage_since_last_result`; `total_cost_usd` é da sessão inteira e só entra
  pela `Task.meter`, como hoje.
- Variáveis novas (`AV_LIVE_SESSIONS`, `AV_LIVE_IDLE_SECS`, `AV_LIVE_BACKGROUND_SECS`,
  `AV_PERMISSION_TIMEOUT_SECS`) entram em `docs/referencia/ambiente.md` (o teste `--test docs` confere) e na
  aba Sistema.

## Alternativas consideradas

- **Processo por turno com `--permission-prompt-tool` apontando para uma ferramenta MCP do daemon.** Dá
  aprovações sem mexer no `Runner`, mas a chamada fica presa no prazo do MCP (600 s, 0026): um usuário longe
  da tela perde o pedido. E não resolve cancelar, abrir mais rápido nem trocar o modo.
- **Rodar o Agent SDK (Node) como processo auxiliar.** É o que o Claude Desktop e o orca usam, mas os dois são
  Electron e já têm o Node no processo principal. Aqui seria um runtime a mais para instalar (o `claude` é um
  binário nativo), um protocolo novo entre o daemon e o auxiliar, uma árvore mais funda para `spawn_agent`,
  `TASK_ENV` e o token atravessarem, e um segundo caminho de leitura ao lado do adapter, já que o modo por
  turno continua. O SDK fica como especificação: os tipos dele descrevem os `control_request` e servem de
  referência para as fixtures. A decisão é revista se o protocolo quebrar entre versões mais de uma vez, ou se
  precisarmos de recursos que só o SDK expõe (hooks por callback, servidor MCP dentro do processo).
- **Aprovação por hook.** O Claude Code dispara hooks em eventos do ciclo de vida, e um hook pode ser uma
  requisição HTTP; o orca tem um para pedido de permissão. O hook `PermissionRequest` pode permitir ou negar, e
  daria aprovação no modo por turno, com o hook apontando para o daemon. Como a alternativa do MCP, não
  resolve cancelar, abrir mais rápido nem trocar o modo, e o prazo do hook não foi lido.
- **ACP para as outras CLIs,** como o orca faz com Grok, Gemini e Cursor. Fora do escopo, e descartado pelo 0007.
- **ACP.** Descartado pelo 0007.
- **PTY interativo como no terminal da tarefa (0019).** A saída é tela, não JSON, e custo e conversa só saem
  lendo o arquivo da sessão, com 2 s de atraso.
- **Um turno do daemon por `result`,** com o turno espontâneo assentando à parte. Uma subtarefa entregaria ao
  pai duas vezes (a primeira com o comando ainda rodando), e revisão e `after` disparariam cedo. Também
  mudaria o que acontece hoje, em que o processo espera os comandos em segundo plano.
- **Não fechar nunca um processo com comando em segundo plano.** Sem prazo, um servidor de desenvolvimento
  esquecido ocuparia uma vaga para sempre.

## Implementação (fases)

1. **Sessão viva, sem UX nova.**
   - `adapters/claude/session.rs` (feito): codificar a mensagem e os `control_request`; ler `control_request`,
     `control_response`, `control_cancel_request`, `command_lifecycle` e os avisos de tarefa em segundo plano;
     filtrar as sugestões de permissão; a invocação da sessão viva e o que muda sem reabrir.
   - `manager/live.rs` (feito): processo, escrita, leitura, ociosidade, teto.
   - `Runner` dividido em abertura e turno; turno aberto pelo CLI; assentamento só com o CLI quieto (feito).
   - `cancel` por `interrupt` e fila sem reabrir (feito); SIGINT antes do SIGTERM no modo por turno (falta: pede
     Linux para compilar e testar o código `cfg(unix)`).
   - `idleCompaction: false` na abertura da sessão viva (feito no adapter); medir no cache o efeito de
     `--add-dir` e de `--tools` (falta).
   - Testes com uma CLI falsa que fala stream-json (`tests/live.rs`), incluindo o turno espontâneo (feito). As CLIs
     falsas de `tests/manager.rs` não falam o protocolo: `Limits::default()` e `Manager::with_binaries` deixam a
     sessão viva desligada, e só `Limits::from_env` (o daemon) a liga, com 4 sem a variável.
   - Variáveis em `docs/referencia/ambiente.md` (feito); na aba Sistema (falta, com a fase 2).

   Onde a fase 1b ficou diferente do texto acima:

   - **Cancelar também para o segundo plano.** Além do `interrupt`, o `cancel` (e o tempo máximo) manda
     `stop_task` para cada comando em segundo plano vivo; sem isso a tarefa cancelada voltaria a rodar quando o
     comando acabasse. Cancelado só com o segundo plano rodando (sem turno da CLI aberto), o turno assenta na hora.
   - **Prazo do `interrupt`:** um só, o do `result` (`TERMINATE_GRACE`); sem `result` nele, a árvore é encerrada,
     tenha vindo ou não o `control_response`. Pedido o fim, qualquer `result` que não seja um sucesso limpo conta
     como cancelamento, o que já cobre o CLI sem `terminal_reason`.
   - **Fila no segundo plano:** a mensagem que sai da fila depois de um `result` com comando vivo entra no mesmo
     turno da tarefa (não soma em `turns`, para não mexer na declaração do item planejado nem nas entregas, que
     contam por turno). A que pede outra invocação (anexo numa pasta que o processo não liberou) espera o fim do
     turno, como antes.
   - **O `uuid` não fica no evento `UserMessage`:** a confirmação da entrega usa o `uuid` só em memória (o
     `command_lifecycle` `started`, o eco ou o `system/init` que vem depois dele). Guardar no evento fica para
     quando alguém precisar (voltar a uma mensagem, `rewind_files`).
   - **Eventos novos:** `EventKind::CliTurn { summary }` (o turno que o CLI abriu, no lugar do `UserMessage`) e
     `EventKind::Notice { text }` (queda para o modo por turno e segundo plano encerrado), além de
     `WaitReason::Background`.
   - **Saída atrasada** (sem turno preso) vai para o log sem os eventos que não são conversa (parcial, contexto,
     sessão, limites e status).
   - **Excesso:** o processo ocioso que sai para abrir outro recebe `end_session` sem que o novo espere ele sair.
   - **Detalhes que a revisão da fase 1b pediu:**
     - a `reconcile` compara com o que o processo tem agora (a abertura mais os controles aceitos,
       `session::applied`), não com a abertura;
     - a mensagem está atendida quando o `result` a lista em `user_message_uuids` ou o `command_lifecycle` dela
       fecha (`completed`, `cancelled`), com ou sem `system/init` próprio; um `init` só é o dela depois do `started`
       dela, e o que vem depois do aviso de uma tarefa que acabou é da CLI;
     - o que a CLI escreve depois do fim e o turno não leu volta ao processo, na ordem: um `system/init` ali vira
       turno da CLI;
     - o processo com um turno da CLI abrindo conta como ocupado (não sai pelo teto nem por ociosidade), e o que ele
       guardou vai para o log se ele fechar ou sair;
     - a saída atrasada só é gravada sob `claims` e com a tarefa sem turno (o `Runner` e o terminal numeram por conta
       própria);
     - cancelar passa por cima do fim que o daemon já pedia (prazo, segundo plano);
     - continuar a sessão de uma tarefa (`continue_session`) fecha o processo vivo ocioso dela antes.

   Fumaça com o CLI real (2.1.334, Windows, `--model haiku`, quatro turnos: dois, um `interrupt` e mais um): um
   processo só, o `interrupt` assentou o turno em `cancelled` em 50 ms e a mensagem seguinte foi respondida pelo
   mesmo processo. A sessão gravou as respostas como `claude-sonnet-5-5`, não como Haiku: a fumaça usava `read_only`,
   e no modo `plan` o 2.1.334 troca o Haiku pelo Sonnet (o `system/init` diz `haiku`); ela passou a usar `edit`. O segundo e o terceiro turnos ainda gravaram 23 mil e 16 mil tokens no cache: falta entender por quê
   antes de contar com os 95% a 99% da tabela acima.
2. **Aprovação.**
   - `Autonomy::Ask`, `EventKind::PermissionRequest` e `PermissionDecision`, `WaitReason::Permission`
     (`cargo bindings`) (feito, 2a).
   - A rota de resposta, com o destino das sugestões reescrito para a sessão (feito, 2a).
   - No app: cartão no `Transcript.tsx`, opção "Perguntar" no `ComposerLine`, textos em `en` e `pt`, testes
     `*.agent.test.tsx` (2b).
   - Docs: `autonomia.md`, `ciclo-da-tarefa.md`, `api-rest.md` (feito, 2a).
   - As variáveis da sessão viva e `AV_PERMISSION_TIMEOUT_SECS` na aba Sistema (falta).

   Onde a fase 2a ficou diferente do texto acima:

   - **Recusar ou rebaixar.** `ask` escolhido pelo usuário onde não vale é recusado com o motivo: fora do Claude
     Code (também num preset), sem a sessão viva (`AV_LIVE_SESSIONS=0`), numa tarefa agendada ou repetida, e numa
     subtarefa ou tarefa de terminal pela conversa (`autonomy` da mensagem). O que chega sem escolha do usuário vira
     `edit`: pedido no `delegate`, herdado do pai ou do preset, reenvio de uma subtarefa e delegação de um terminal.
     A tarefa de um terminal também não recebe `ask` (é de topo, mas quem lê o resultado é a sessão), e `ask` não
     pode ser o teto dos terminais. Na ordem das variantes, `ask` fica entre `edit` e `full` (o teto de autonomia de
     um plugin compara por ela).
   - **Mais campos nos eventos:** `PermissionRequest` leva `tool_use_id?` (para ligar ao `tool_call`) e
     `description?`; `PermissionDecision` leva `message?` (o motivo de uma negação) e `suggestion?` (o índice
     liberado). As sugestões vão na forma do app (`PermissionSuggestion`, em `snake_case` e sem destino), e a rota
     escolhe uma pelo índice; num `cancelled` ou `shutdown`, `allow` é `false` (nada foi permitido pelo daemon).
   - **Rota:** corpo `{decision: "allow" | "deny", message?, suggestion?}`, resposta `204`; a decisão chega ao log
     pelo turno, que numera os eventos. Pedido já decidido ou de outra tarefa: `409` com `permission_not_open`.
   - **Quem guarda os pedidos é o dono do processo** (`live::Actor`), que escreve a resposta, conta o prazo e
     entrega a decisão; vale a primeira. Um pedido que chega sem turno da tarefa para mostrá-lo é negado na hora;
     o de um turno da CLI que não virou turno da tarefa vai ao log e acaba pelo prazo. Se o daemon encerra a árvore
     porque o `result` do `interrupt` não veio, é o turno que grava o `shutdown` dos pedidos que ficaram.
   - **Modo por turno de uma tarefa `ask`** (todas as sessões ocupadas, `initialize` recusado): `--permission-mode
     default` sem `--permission-prompt-tool`, com o aviso (`notice`) dizendo que ninguém aprova naquele turno.
   - "Permitir sempre" com `setMode` muda o modo do processo sem passar pela reconciliação: dura enquanto o processo
     vive, como as regras, e o turno seguinte não o desfaz.
   - **O motivo da negação vai dito como do usuário** ("O usuário negou esta ferramenta. Motivo dele: …"); no log fica
     o texto dele. Na fumaça abaixo, a mensagem crua chegou como resultado da ferramenta e o Haiku se recusou a
     segui-la ("veio do resultado da ferramenta, não de você"). A frase nova não foi conferida com a CLI real.

   Fumaça com o CLI real (2.1.334, Windows, Haiku, `ask`, pasta temporária, `cargo test -p av-core --test live
   fumaca_ask -- --ignored`): o `Write` pediu com a sugestão `setMode acceptEdits` e, permitido, gravou o arquivo; o
   `node -e "console.log(42)"` pediu com a regra `Bash(node -e "console.log(42)")` e, permitido com ela (só
   `session`), imprimiu 42; o mesmo comando no turno seguinte rodou sem perguntar; o `console.log(43)` negado com
   motivo foi pedido de novo pelo modelo, negado de novo, e o turno acabou em `success`. Nenhum
   `.claude/settings*.json` na pasta. Um processo só, quatro turnos, US$ 0,0103 a preço de lista, 97% a 99% da
   entrada lida do cache do segundo turno em diante.
   - **A fase 2a também corrigiu uma corrida da 1b:** o fim de um turno soltava o processo (`busy = false`) quando o
     dono dele tratava o `Detach`, o que podia cair depois de o turno seguinte já o ter ocupado; o teto podia então
     despejar um processo no meio de um turno. Agora quem ocupa recebe um número e só ele solta (`Entry::claim`), e o
     `Runner` solta na hora em que o turno acaba, sem esperar o dono do processo tratar o `Detach`.
3. **Trocas e abertura antecipada.**
   - Troca de modelo por `set_model` na conversa (feito no backend: o `model` da mensagem chega ao processo vivo por
     controle, e voltar ao padrão da conta reabre); o aviso de releitura do cache é do app (falta).
   - Opção de prazo do cache por conta (feito no backend: `CacheTtl`, `PUT /api/accounts/claude/{account}/cache-ttl`,
     `cache_ttl` e `cache_ttl_effective` em `GET /api/accounts/claude`, `docs/guias/app/contas.md`); textos em `en` e
     `pt` e o controle nas Configurações (falta, app).
   - Abrir a sessão quando o usuário começa a digitar (feito no backend: `Manager::warm_session` e
     `POST /api/tasks/{id}/warm`); chamar ao digitar (falta, app).
   - Imagem como bloco de conteúdo depois de conferida, mantendo o caminho no prompt como alternativa (falta).

   Onde a fase 3 (backend) ficou diferente do texto acima:

   - **O prazo do cache mora numa chave própria** (`claude_cache_ttl` em `settings`, pelo nome da conta), fora da lista
     de pastas: salvar pastas e apelidos não o apaga, e bancos antigos abrem sem ela. Vai no ambiente da invocação
     (não no da conta, `account_env`), para a `reconcile` ver a troca e reabrir. A tarefa sem conta usa a escolha da
     conta principal, que é a pasta que a CLI dela usa. O terminal da tarefa não recebe o prazo.
   - **O prazo em vigor que o app mostra** sem escolha é 1 h quando a conta já registrou limites de plano (assinatura) e
     5 min senão; a assinatura gastando créditos (5 min) não se distingue. A hora da última atividade é o
     `finished_at` da tarefa, que todo fim de turno grava: nenhum campo novo.
   - **Aquecer segura `claims` da tarefa até o `initialize` responder**, para uma mensagem, o terminal ou mesclar no
     meio esperarem e acharem o processo aberto. Responde `200 {outcome}` também quando não abre (teto cheio, tarefa
     ocupada, sem sessão, fora do Claude Code): não é erro. A rota tem linha em `scopes.rs` (`tasks:write`): abre o
     processo de uma tarefa que já existe, o que mandar uma mensagem (mesmo escopo) já faz, e menos.
   - O nome do prazo para a CLI (`CLAUDE_CODE_PROMPT_CACHE_TTL`, `5m` ou `1h`, com precedência sobre a configuração)
     foi lido no binário do 2.1.334; a troca não foi conferida com a CLI real.
