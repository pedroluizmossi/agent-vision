---
id: ciclo-da-tarefa
title_en: Task lifecycle
category: concepts
order: 20
icon: Workflow
---

# Ciclo da tarefa

Se a tarefa ainda não começou, confira as [esperas antes de abrir a CLI](#esperas-antes-de-abrir-a-cli).
Se o agent já respondeu, consulte os [estados](#estados) para saber se ainda falta uma revisão.
Se o daemon reiniciou, veja [como retomar tarefas interrompidas](#interrompidas-na-subida-do-daemon).
As regras estão no `//!` de `crates/core/src/manager/mod.rs` e no `Runner` (`manager/runner.rs`).

## Estados

> Versão interativa, com links para o código: [ciclo da tarefa](../diagramas/ciclo-da-tarefa.html)
> (abra no navegador a partir de um clone; todos os diagramas em [`docs/diagramas`](../diagramas/README.md)).

O estado (`TaskStatus`) é o do **trabalho**, e não só o da CLI: o turno pode ter acabado e o trabalho não
([ADR 0021](../contribuir/decisoes/0021-status-e-o-estado-do-trabalho.md)). São oito:

| Estado | Quando |
| ------ | ------ |
| `queued` | Criada e ainda sem a CLI aberta: esperando horário, dependência, pausa do projeto ou vaga. Também é o estado de uma tarefa que recebeu uma mensagem nova e vai abrir a CLI de novo. |
| `running` | A CLI do agent está aberta. |
| `waiting` | O turno acabou bem e há [entregas de subtarefas](#entregas-de-subtarefas) em aberto. |
| `blocked` | O turno acabou bem e há uma entrega retida, que espera o usuário. |
| `review` | A tarefa terminou bem e a [worktree](worktrees.md) própria continua aberta, para mesclar ou descartar. |
| `completed` | A tarefa terminou bem e não tem nada para revisar: sem worktree própria aberta, ou uma [subtarefa que não mudou nada](../guias/app/revisao.md#subtarefas-que-não-mudaram-nada). |
| `failed` | A CLI terminou com erro, passou do tempo máximo, não abriu, ou o daemon caiu com ela rodando. |
| `cancelled` | O usuário cancelou, ou a dependência dela não terminou bem. |

Cada regra olha um de dois grupos:

| Grupo | Estados | Decide |
| ----- | ------- | ------ |
| CLI fechada (`is_idle`) | todos, menos `queued` e `running` | mandar mensagem, abrir o terminal, apagar |
| trabalho acabado (`is_settled`) | `review`, `completed`, `failed`, `cancelled` | `after`, revisão automática, `wait`, avisos, webhook, limpeza, mesclar e descartar |

Quem **terminou bem** (`succeeded`) está em `review` ou `completed`. Dos estados de trabalho acabado a tarefa
só sai se você continuar a conversa, com duas exceções: mesclar ou descartar a worktree leva `review` a
`completed`, na mesma gravação, e a subtarefa que não mudou nada passa a `completed` um dia depois de quem a delegou terminar. Uma tarefa `failed` ou `cancelled` que perde a worktree continua como estava.


```mermaid
stateDiagram-v2
    [*] --> queued: envio
    queued --> running: CLI aberta
    queued --> cancelled: cancelada esperando<br/>ou dependência falhou
    queued --> failed: daemon reiniciou
    running --> review: saiu bem,<br/>worktree aberta
    running --> completed: saiu bem,<br/>sem worktree aberta
    running --> waiting: saiu bem,<br/>entregas em aberto
    waiting --> queued: entrega abre um turno<br/>ou nova mensagem
    waiting --> blocked: não deu para entregar
    blocked --> waiting: tentar de novo
    blocked --> queued: entrega ou nova mensagem
    waiting --> completed: última entrega fechou
    waiting --> cancelled: cancelada
    blocked --> cancelled: cancelada
    review --> completed: mesclada ou descartada
    running --> failed: erro, tempo máximo<br/>ou daemon reiniciou
    running --> cancelled: cancelada
    review --> queued: nova mensagem
    completed --> queued: nova mensagem
    failed --> queued: nova mensagem
    cancelled --> queued: nova mensagem
    review --> [*]
    completed --> [*]
    failed --> [*]
    cancelled --> [*]
```

Reenviar (**Reenviar como nova**, `av retry`) e a tentativa automática não mudam o estado da tarefa
original: criam uma tarefa nova, ligada à anterior por `retry_of`.

Enquanto está em `queued`, a tarefa diz por que ainda não começou em `waiting` (`WaitReason`):
`schedule` (horário), `dependency` (outra tarefa), `paused` (projeto pausado), `subtask` (fila de subtarefas) ou
`slot` (vaga). O campo
é limpo quando a CLI abre. Em `running`, `background` diz que o agent está livre e só espera o que deixou rodando
([sessão viva](#sessão-viva)): o turno da CLI acabou com um comando em segundo plano vivo, e a tarefa só assenta quando ele
acabar, ou o turno segue aberto e o agent não faz mais nada até lá;
`permission` diz que a CLI espera você responder uma pergunta ([resposta](#esperando-uma-resposta)).

## Envio

Ao receber uma tarefa (`POST /api/tasks`, `av run`, o **Delegar tarefa** do app ou outro agent pelo
MCP), o daemon prepara o pedido (`prepare_spec`, o mesmo que gera a prévia do envio) e depois o valida:

- **Copia o preset**, se houver: o nome vira a função (`role`), e vêm junto as instruções, para quais
  presets ela pode delegar e os plugins que ela usa.
- **Acrescenta as instruções do projeto** mais específico que contém a pasta, depois das do preset.
- **Critérios de aceite** (até 20) entram nas instruções, normalizados, sem repetir num reenvio, e vão
  também para o prompt da revisão automática.
- **Conta do Claude Code** (`account`): só vale para o Claude Code e precisa ser uma conta conhecida.
  É herdada pelas subtarefas e pela revisão.
- A pasta precisa existir; `~` é expandido e o caminho vira absoluto.
- Tempo máximo entre 1 segundo e 24 horas; esforço com uma palavra curta.
- Horário (`start_at`) nos próximos 31 dias; **Repetir todo dia** precisa de horário; no máximo 3
  tentativas automáticas; a tarefa de que ela depende não pode já ter falhado ou sido cancelada.

Como preset e instruções são **copiados** no envio, editar um preset ou as instruções do projeto nunca
muda tarefas existentes ([ADR 0006](../contribuir/decisoes/0006-tarefa-copia-preset-no-envio.md)).

Com **Isolar numa worktree**, a worktree é criada já no envio ([Worktrees](worktrees.md)). As regras de
etiqueta automática acrescentam etiquetas só às tarefas do usuário (não às subtarefas); num reenvio, as
etiquetas da tarefa original vão junto.

Quem automatiza pode mandar no envio (`Manager::submit_with`; na API, `POST /api/tasks`) um `meta` inicial ([abaixo](#campos-do-usuário))
e um `client_ref`: um texto de 1 a 128 bytes (`[A-Za-z0-9._:-]`) que torna o envio **idempotente**. Enviar de
novo com um `client_ref` que já existe devolve a tarefa que o usou, sem criar outra, mesmo com vários
envios ao mesmo tempo (a checagem e a gravação ficam sob a trava do `Manager`, e o índice único
`tasks_client_ref` garante o mesmo no banco). O `client_ref` fica só na tarefa enviada: reenvio,
repetição diária, revisão automática e subtarefas nascem sem ele.

## Esperas antes de abrir a CLI

Depois de criada, a tarefa do usuário passa por quatro esperas, nesta ordem. A subtarefa tem ainda uma quinta, a
[fila de subtarefas](#fila-de-subtarefas). Cada uma grava o motivo em `waiting`.

```mermaid
flowchart LR
    A[queued] --> H{horário?}
    H -- "start_at no futuro" --> H1[espera o horário] --> D
    H -- não --> D{depende de outra?}
    D -- sim --> D1[espera ela concluir] --> P
    D -- não --> P{projeto pausado?}
    P -- sim --> P1[espera retomar] --> V
    P -- não --> V{há vaga?}
    V -- não --> V1[fila do projeto] --> R
    V -- sim --> R[running]
    D1 -- "falhou, cancelada<br/>ou apagada" --> X[cancelled]
```

1. **Horário** (`start_at`): a tarefa agendada espera o horário relendo o relógio a cada minuto (por
   causa de suspensões da máquina). Vale só para o primeiro turno: uma mensagem mandada depois não espera. Com
   **Repetir todo dia** (`repeat_daily`), ao começar ela já cria a próxima para o mesmo horário local do dia
   seguinte. Se a próxima não pode ser criada (o modelo foi bloqueado, por exemplo), a repetição acaba e a
   conversa diz por quê.
2. **Dependência** (`after`): só começa quando a outra tarefa terminar bem (`review` ou
   `completed`). O daemon confere a
   cada aviso do barramento e a cada 2 s. Se a anterior falhar, for cancelada ou apagada, esta é
   cancelada sem abrir a CLI, com o motivo no resumo. Se a que falhou ainda tem uma
   [tentativa automática](#tentativa-automática), esta espera por ela. Se a anterior terminou com uma pergunta, ela não acabou: esta
   espera a resposta e o turno seguinte, ou você encerrar a tarefa.
3. **Pausa do projeto** (`Project.paused`): enquanto o projeto mais específico da pasta estiver pausado,
   as tarefas novas do usuário esperam, também as que já estavam na fila por uma vaga. Subtarefas ligadas a um item também esperam a retomada do projeto do item. As demais seguem normalmente.
4. **Vaga** (`AV_MAX_RUNNING`): com o limite configurado, cada projeto (ou pasta fora de projetos) roda
   no máximo esse número de tarefas do usuário ao mesmo tempo; as outras esperam numa fila por ordem de
   envio. Subtarefas não entram na fila: o pai já ocupa a vaga.

**Começar agora** (`av start`, `POST /api/tasks/{id}/start-now`) marca a tarefa como forçada e ela pula
todas as esperas que ainda faltam, inclusive a fila (roda fora dela, sem ocupar vaga), exceto as dependências do item
planejado: quem espera o aceite delas é recusado.

Cancelar durante qualquer espera leva a tarefa a `cancelled` sem abrir a CLI, com o motivo no resumo
(por exemplo "cancelada enquanto esperava na fila"). A mensagem que esperava fica na conversa, para você
ler ou mandar de novo, mesmo sem o agent tê-la recebido.

### Fila de subtarefas

Uma subtarefa invocada (`delegate` ou `send`) roda se houver vaga na árvore (`AV_MAX_SUBTASKS`); senão espera em
`queued` e abre por ordem de chegada. As tarefas que os terminais delegam esperam do mesmo jeito, com as vagas
contadas por projeto ([ADR 0023](../contribuir/decisoes/0023-fila-de-subtarefas.md)).

- **Não ocupa vaga** quem está em `waiting` ou `blocked`, nem quem está dentro da ferramenta `wait`: senão as
  filhas que esperam netas travariam a árvore. Ao voltar do `wait` a tarefa segue rodando, mesmo que por um
  instante passe do limite.
- **Não disputam vaga** os turnos de entrega, a mensagem do usuário e a revisão automática.
- **Ao abrir**, o daemon confere de novo nas revisões se a worktree revisada segue aberta e parada (senão, `failed`). A worktree da subtarefa nasce aqui, do
  commit daquele momento; se não der para criá-la, `failed`. O motivo é entregue a quem a invocou.
- Cancelar e **Começar agora** valem na fila (o segundo a fura, sem ocupar vaga). Para apagar, cancele antes.

## Execução e fim do turno

Com as esperas cumpridas, o `Runner` abre a CLI (ver [Arquitetura](arquitetura.md#de-uma-tarefa-a-um-processo-e-de-volta)),
grava `started_at` e passa a tarefa para `running`. A CLI roda num grupo de processos próprio (no Windows,
num Job Object). O fim do turno decide o estado:

| Como terminou | Estado |
| ------------- | ------ |
| Processo saiu com sucesso e o `result` não veio com erro | `blocked` com entrega retida; `waiting` com entrega em aberto; `review` com a worktree própria aberta; senão, `completed` |
| Processo saiu com sucesso, mas o `result` veio com erro | `failed` |
| Processo saiu com código diferente de zero | `failed` ("processo terminou com ...") |
| Passou do **tempo máximo** (`timeout_secs`) | `failed`: a CLI é encerrada e o motivo começa com "tempo máximo de" |
| Cancelada | `cancelled` |

Para encerrar a CLI (cancelamento ou tempo máximo), o daemon manda `SIGTERM` ao grupo de processos e,
depois de até 5 s, `SIGKILL` ao que ainda restar dele. Na [sessão viva](#sessão-viva), ele primeiro
pede para a CLI interromper o turno, e o processo continua aberto. No Windows, o Job Object é encerrado na hora (`TerminateJobObject`: o
Windows não tem um aviso equivalente ao `SIGTERM`).

O que a CLI deixou rodando em segundo plano (um servidor que o agent subiu, por exemplo) tem destino
diferente em cada sistema quando o turno acaba: no Linux, continua; no Windows, o job fecha com o fim do
turno e encerra o que sobrou. Para um processo que deve ficar de pé, use os [serviços](../guias/servicos.md)
([Windows](../comecar/windows.md#o-que-muda-em-relação-ao-linux)), que o agent também sobe e lê pelas ferramentas
do MCP ([decisão 0032](../contribuir/decisoes/0032-servicos-e-segundo-plano-na-conversa.md)).

Cancelar uma tarefa cancela junto tudo o que ainda não terminou abaixo
dela. As que estão em `waiting` ou `blocked` não têm CLI aberta: passam a `cancelled` na hora, antes de as
subtarefas serem encerradas, e o fim de uma filha não abre turno num pai cancelado.

Quando o daemon desliga (`Ctrl+C`, `av daemon stop`, `SIGTERM` ou `SIGHUP` no Linux, ou o app fechando com
**Parar tudo e fechar**), ele encerra do mesmo jeito as CLIs de todas as tarefas em andamento, mas não muda o estado delas: ficam `running` no
banco e a próxima subida as trata como [interrompidas](#interrompidas-na-subida-do-daemon).

Continuar uma tarefa e delegar conferem o estado e agem sob uma trava (por tarefa e por árvore): dois
envios de mensagem ao mesmo tempo abrem um turno só (o outro recebe `409`), e chamadas de delegação em
paralelo não passam do limite de subtarefas.

A saída da CLI é lida linha a linha com teto de 32 MiB por linha; o que passa disso é descartado e vira
um evento `raw` com o tamanho.

Numa falha, o daemon procura a causa provável nos erros do turno (stderr, erros e resultado com erro) e
grava em `failure` (`FailureKind`), que o app usa para sugerir o que fazer:

| `failure` | Reconhecido por (exemplos) |
| --------- | -------------------------- |
| `timeout` | a mensagem do tempo máximo |
| `rate_limit` | "rate limit", "too many requests", "usage limit", "hit your 5-hour limit", "quota", "overloaded", "429", ou o aviso da CLI de que a janela do plano foi recusada, se nenhum outro motivo aparece |
| `auth` | "not logged in", "unauthorized", "invalid api key", "401" |
| `context` | "prompt is too long", "context window", "maximum context" |
| `network` | "econnrefused", "connection refused", "fetch failed", "dns error" |

No fim de cada turno o daemon também fecha a conta de tokens e custo
([Custos e limites](custos-e-limites.md)).

### Revisão automática

Com **Revisar ao concluir com** (`review_with`) e a tarefa isolada numa worktree, quando ela conclui e a
worktree ainda está aberta o daemon cria uma **subtarefa** com o preset escolhido, na mesma
worktree. O prompt leva o pedido original, o diff (cortado em 40 mil caracteres) e, se houver, os
critérios de aceite para conferir um a um. A revisão roda com a autonomia do preset (em Total, roda os testes) e as
instruções pedem que não edite arquivos. O resultado vem na [ficha da revisão](../guias/app/backlog.md#ficha-da-revisão).
Ela fica na árvore da tarefa. Se o preset de revisão foi apagado, ela não é criada.

### Tentativa automática

Com **Se falhar, tentar de novo** (`auto_retry`, até 3), uma tarefa que **falha no primeiro turno** (falha,
não cancelamento) é reenviada sozinha depois de uma espera. Uma tarefa marcada como interrompida na
subida do daemon não dispara a tentativa: ela falha fora do Runner, que é quem agenda o reenvio. Cada reenvio é uma tarefa nova com uma
tentativa a menos. A espera é `AV_RETRY_DELAY` (padrão 10 s) multiplicado pelo número da tentativa:
a primeira espera 1 × o atraso, a segunda 2 ×, a terceira 3 ×, qualquer que seja o total pedido. O número
sai da cadeia de reenvios automáticos seguidos (`retry_of`); um reenvio manual recomeça a contagem.
Quem age durante a espera passa na frente: reenviar, mandar uma mensagem, concluir ou **Parar tudo** cancela a tentativa.

Um reenvio (automático ou não) limpa o horário, a repetição e a dependência, que já foram cumpridos na
original; um reenvio de subtarefa continua no mesmo lugar da árvore; se o preset da original foi
apagado, ele usa o que a tarefa tinha copiado.

### Volta depois do limite do plano

Com a opção ligada ([Ajudas ao agent](../referencia/configuracoes-do-app.md#ajudas-ao-agent)), uma tarefa do usuário que falha com `rate_limit` guarda em
`limit_resume` a hora em que o plano renova, com uma folga de 30 segundos a quatro minutos e meio. Na hora, o daemon manda uma mensagem pela
mesma sessão. Quem ainda tem tentativa automática segue por ela, e **Parar tudo** desmarca a volta.
O usuário também pode pedi-la numa conversa só, com a opção desligada. Se um comando em segundo plano ainda segura a tarefa, a volta é marcada
assim que a resposta falha, e na hora a mensagem entra no mesmo processo, sem parar o comando. As regras estão na
[ADR 0106](../contribuir/decisoes/0106-continuar-depois-do-limite-do-plano.md).

## Continuar a conversa

Uma tarefa parada pode receber outra instrução (`POST /api/tasks/{id}/messages`, `av send`, o campo de
mensagem no chat da tarefa). O daemon:

1. recusa se a tarefa ainda está rodando ou na fila, se a worktree dela já foi mesclada ou descartada
   (reenvie como tarefa nova), ou se ela concluiu sem registrar sessão;
2. volta a tarefa para `queued`, limpa resultado, código de saída e a marca de interrompida, e soma um
   em `turns`;
3. abre a CLI de novo retomando a sessão (`--resume` no Claude Code e no Oh My Pi, `resume` no Codex),
   com a mensagem como prompt. O turno refaz as esperas do começo, menos o horário: a
   dependência é conferida de novo (se a tarefa anterior foi apagada, a continuação é cancelada), e
   pausa e vaga valem como no envio.

Se a tarefa falhou ou foi cancelada antes de a CLI registrar a sessão (a primeira mensagem parada logo no começo,
por exemplo), a mensagem abre uma sessão nova, na mesma tarefa. O que já tinha sido pedido vai junto, com os
anexos, e o log mostra só o que você escreveu.

Antes de mandar a mensagem, o daemon confere o que mudou em volta da conversa e junta os [avisos ao agent](../guias/app/tarefa.md#avisos-ao-agent) no
fim dela ([ADR 0105](../contribuir/decisoes/0105-avisos-ao-agent-junto-da-mensagem.md)). O log guarda a mensagem como você a escreveu e, em seguida,
o evento `turn_notes`.

O turno usa o processo que ficou aberto ([sessão viva](#sessão-viva)); no modo por turno, cada um é um processo
novo. Custo e tokens são somados por turno.

A mensagem pode levar:

- **arquivos anexados** (`attachments`, de qualquer tipo), guardados antes pelo daemon na pasta de
  anexos da tarefa: as imagens vão ao Codex por `--image` e, na sessão viva do Claude Code, como bloco
  `image` em base64 dentro da mensagem (ADR 0030; a grande demais vai pelo caminho); o resto, e tudo no Oh My
  Pi e no modo por turno do Claude Code, vai pelo caminho no fim do prompt e a CLI lê o arquivo (no Claude,
  com a pasta liberada por `--add-dir`, que na sessão viva vai sempre, mesmo sem anexo);
- uma **nova autonomia**, um **novo modelo** ou um **novo esforço**, que ficam no `spec` e valem desse turno em diante.

**Fila.** Com a tarefa rodando, `queue: true` guarda a mensagem em `queue` (campo do usuário, até 20)
em vez de recusar. No fim de um turno que acabou **bem** o daemon manda a primeira da fila (depois dos
entregas de subtarefas, se houver), uma por turno. Turno que falha ou é cancelado segura a fila; uma
mensagem enviada na hora destrava, e a fila volta a andar quando esse turno concluir. A mensagem da fila pode levar um
esforço novo (`effort`), que passa a valer quando ela sai. Se ela não pode sair (a worktree foi mesclada, a CLI não
está instalada), fica na fila, e a conversa mostra o motivo.

Duas variações:

- **Continuar uma sessão local** (`continue_session`) cria uma tarefa nova que já começa retomando uma
  sessão feita fora do daemon, na pasta da sessão e sem worktree.
- **Continuar em tarefa nova** (no app) abre o Delegar com um prompt que resume a tarefa anterior; o
  envio é uma tarefa comum.

## Sessão viva

O processo da CLI fica aberto entre os turnos da tarefa
([ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md)). O daemon fala com ele nos dois sentidos, no
protocolo de cada CLI: `stream-json` no Claude Code, `app-server` no Codex, `--mode rpc` no Oh My Pi e, no Antigravity, a ponte
`av agy-hub`, que sobe o hub da CLI ([ADR 0057](../contribuir/decisoes/0057-hub-do-antigravity.md)). A mensagem de cada turno vai pelo stdin, e o começo e o fim do turno saem do que a CLI escreve. O que muda de uma
CLI para outra está em [Compatibilidade entre as CLIs](../referencia/paridade-entre-clis.md). Para o usuário, nada muda na conversa: a segunda mensagem em
diante só não paga a abertura da CLI. As regras estão no `//!` de `crates/core/src/manager/live.rs`.

- **Abertura.** O primeiro turno abre o processo (com `--resume` se a tarefa já tem sessão) e confere a CLI
  pelo controle `initialize`. Se ela recusar ou não responder, o turno roda no modo por turno e o log da tarefa
  diz por quê (evento `notice`).
- **O trabalho só assenta com a CLI quieta**: um `result` sem comando em segundo plano vivo. Se a CLI deixou um
  comando rodando, a tarefa segue `running` com `waiting = background`; quando ele acaba, a CLI volta a falar
  sozinha (evento `cli_turn`, com o aviso do comando) e o turno da tarefa continua até ela ficar quieta. Revisão
  automática, `after`, entrega ao pai, webhook e mesclar só disparam depois, uma vez. A espera tem fim: o tempo
  máximo da tarefa vale sobre o turno inteiro, e `AV_LIVE_BACKGROUND_SECS` (padrão 2 h 30 min) encerra o que
  sobrou. A lista do que roda vai ao log a cada mudança (evento `background_tasks`), e o app para um comando pela
  rota `POST /api/tasks/{id}/background/{task_id}/stop`: a CLI não volta a falar depois de um comando parado, e
  parado o último, o turno assenta.
- **Turno que a CLI abre sozinha** com a tarefa parada (um comando em segundo plano que sobreviveu ao turno)
  vira um turno da tarefa, com o evento `cli_turn` no lugar da mensagem.
- **Fila.** A próxima mensagem da fila vai pelo stdin do mesmo processo. Com um comando em segundo plano vivo
  depois de um `result` que acabou bem, ela já vai, no mesmo turno da tarefa (sem somar em `turns`), com os anexos e o
  esforço dela. A que pede outro processo (voltar ao esforço padrão) espera o fim do turno, com `at_turn_end`. No Oh My Pi
  o turno da CLI fica aberto enquanto o comando roda, e a mensagem entra nele. O resultado de uma subtarefa e o
  [aviso de uma espera](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) entram do mesmo jeito, depois da fila.
- **Scripts do Claude Code (Code Mode).** O agent escreve um script e espera o resultado com o turno aberto. A CLI não conta essa
  espera ao daemon, que a lê no histórico da sessão quando um comando do script passa de 3 segundos: a tarefa fica com
  `waiting = background`, e a mensagem que entra no turno acaba a espera na hora. A que está na fila continua nela.
- **No Codex**, o comando que passa do fim do turno também segura a tarefa, com a mesma lista e o mesmo botão de parar.
  A CLI não volta a falar quando ele acaba: acabado o último, o turno assenta.
- **Cancelar interrompe:** o daemon pede à CLI para parar o turno (e os comandos em segundo plano), o turno
  assenta como `cancelled` e o processo continua aberto para a próxima mensagem. No Codex, interromper o turno não
  para o comando: o daemon pede o fim dele à parte. Quando a CLI não tem como encerrar só o comando (o
  Oh My Pi com um comando em segundo plano), o processo dela é encerrado e o turno seguinte retoma a sessão em outro. Sem resposta em 5 s, a árvore
  de processos é encerrada como no modo por turno. O tempo máximo da tarefa vale por turno, do mesmo jeito.
- **O que muda sem reabrir:** o esforço, em todas as CLIs, e no Claude Code também o modo de permissão e o modelo. Conta,
  persona, MCP, uma autonomia que troca as ferramentas e voltar ao esforço padrão fecham o processo, e o turno abre outro
  com `--resume`.
- **Quando o processo fecha:** sem turno por `AV_LIVE_IDLE_SECS` (padrão 10 min); quando há mais de
  `AV_LIVE_SESSIONS` (padrão 10; sai o ocioso mais antigo, e com todos ocupados o turno roda no modo por turno);
  ao abrir o terminal da tarefa (antes do PTY: nunca duas CLIs na mesma sessão); ao mesclar ou descartar a
  worktree; ao apagar a tarefa; e no desligamento do daemon. O fechamento pede `end_session`, fecha o stdin e
  encerra a árvore se ela não sair em 5 s. `AV_LIVE_SESSIONS=0` volta ao processo por turno.
- **Falha do provedor:** quando o modelo não responde e a CLI tenta de novo, a tarefa segue `running` com `retry`
  (tentativa, máximo, motivo e a hora da próxima, o que a CLI informar). Não vai ao log: várias tentativas são um aviso
  só, que some quando o modelo volta a responder.
- **O token do MCP** da tarefa vive com o processo, não com o turno: a CLI pode chamar as ferramentas num turno
  que ela mesma abriu.

### Esperando uma resposta

O Claude Code, o Codex e o Antigravity podem parar e perguntar (`AskUserQuestion`, [ADR 0030](../contribuir/decisoes/0030-perguntas-plano-e-fila-na-conversa.md)),
em qualquer autonomia, numa tarefa do usuário (sem pai, sem revisão, sem agenda ou repetição) com a sessão viva. A
pergunta vira o evento `permission_request`, e a tarefa segue `running` com `waiting = permission`: o quadro a mostra
esperando você. A resposta (`POST /api/tasks/{id}/permissions/{request_id}`, só o token mestre) leva `answers` (pergunta
→ resposta), que o daemon confere (toda pergunta respondida, nenhuma desconhecida, até 2000 caracteres cada) e devolve à
CLI em `updatedInput.answers`; negar é **Pular**, e a CLI recebe "o usuário preferiu não responder". O Codex só aceita
respostas: elas vão pelo id de cada pergunta, e pular manda a lista vazia. O
`permission_decision` guarda as respostas dadas.

O pedido de permissão de qualquer outra ferramenta é negado na hora: ninguém aprova ferramentas no agent-vision
([ADR 0050](../contribuir/decisoes/0050-dois-niveis-de-autonomia.md)).

Todo pedido tem fim, sempre com um `permission_decision` no log, e a espera sai com ele:

| `by` | Quando | O que a CLI recebe |
| --- | --- | --- |
| `user` | Você respondeu. Vale a primeira resposta; a seguinte recebe `409` | a resposta |
| `timeout` | Ninguém respondeu em `AV_PERMISSION_TIMEOUT_SECS` (padrão 30 min) | negação com "sem resposta do usuário" |
| `cancelled` | A CLI desistiu do pedido: o turno foi cancelado (o `interrupt` cancela o pedido aberto) ou um hook `PermissionRequest` seu respondeu antes | nada |
| `shutdown` | O processo caiu ou fechou com o pedido aberto | nada |

Os pedidos abertos ficam só na memória do daemon, junto do processo: não sobrevivem a um reinício. O tempo máximo
da tarefa (`--timeout`) para enquanto ela espera uma resposta e volta a correr depois da decisão. Cancelar a
tarefa com um pedido aberto funciona como sempre: o turno assenta `cancelled` e o processo segue vivo.

### Mensagem no meio do turno

Uma mensagem com `enter_turn` (o padrão do app, [ADR 0073](../contribuir/decisoes/0073-mensagem-entra-no-turno.md)) entra no turno
em andamento da sessão viva sem interromper nada, na ordem da fila. No Claude Code, ela só sai da fila quando o modelo a lê: tirá-la
antes ou parar o turno faz a CLI esquecê-la, e na segunda opção ela continua na fila. Nas outras CLIs, vai pelo mesmo pedido do
**Enviar agora**, uma de cada vez. O que impede o **Enviar agora** de entrar no turno também vale aqui.

### Enviar agora

"Enviar agora" de uma mensagem da fila (`POST /api/tasks/{id}/queue/{item}/send`) manda na hora com a tarefa
parada, também depois de falha ou cancelamento. Com um turno em andamento, a mensagem vai para o começo da fila;
na sessão viva, o `Runner` a põe no turno em andamento sem abortá-lo, e a tarefa assenta uma vez:

| CLI | Como a mensagem entra | O comando em primeiro plano |
| --- | --- | --- |
| Claude Code | a mensagem e o `interrupt` com `send_now` | passa para o segundo plano |
| Codex | `turn/steer`, lida depois da etapa atual | continua |
| Oh My Pi | `steer` | passa para o segundo plano |
| Antigravity | `NEXT_INVOCATION` do hub, lida depois da etapa atual | continua |

Se o turno acabar antes de o agent ler a mensagem, ela abre o seguinte, uma vez só. Com uma pergunta aberta, a
mensagem espera a decisão; a que pede outro processo (voltar ao esforço padrão) sai no fim do turno, a primeira da fila.
No modo por turno ela também sai no fim. Nos dois casos o item da fila diz isso (`at_turn_end`). No Codex, um esforço novo
mandado no meio do turno só vale a partir do turno seguinte.

### Soltar o agent de um comando

Um comando demorado em primeiro plano segura o agent: ele não responde até o comando acabar. **Mandar para o segundo
plano**, ao lado do comando em andamento na conversa (`POST /api/tasks/{id}/background`), solta o agent sem parar o comando,
como o Ctrl+B do terminal do Claude Code:

| CLI | Como |
| --- | --- |
| Claude Code | controle `background_tasks`; vale também para os subagents em primeiro plano |
| Codex, Oh My Pi | uma mensagem curta entra no turno, como em **Enviar agora**, e aparece na conversa |
| Antigravity | não tem o botão: a CLI espera um comando por até 10 segundos e o deixa em segundo plano sozinha |

O botão aparece quando o comando passa de 3 segundos.

## Entregas de subtarefas

O resultado de toda subtarefa que uma tarefa invoca (`delegate` ou `send`) chega a ela assim que a subtarefa
assenta ([ADR 0022](../contribuir/decisoes/0022-entrega-de-subtarefas.md)). Não há opção a ligar. Cada
invocação é uma linha de `task_deliveries`, criada na mesma transação que grava o turno da subtarefa:

| Estado | Quando |
| ------ | ------ |
| `pending` | a subtarefa não assentou (em `waiting` ou `blocked` ela ainda trabalha) |
| `ready` | assentou; espera entrar no turno de quem a invocou ou esse turno acabar, ou o projeto ser retomado |
| `sending` | a mensagem que a leva saiu, num turno novo ou no que está em andamento, e a CLI ainda não a confirmou |
| `delivered` | a CLI confirmou com o primeiro evento (na sessão viva do Claude Code, com o `command_lifecycle` ou o eco da mensagem que leva a entrega) |
| `read` | quem a invocou leu o fim antes, por `wait` ou `result` |
| `held` | não deu para abrir o turno; o motivo fica em `reason` (texto) e `reason_code` |
| `dropped` | não será entregue: quem invocou foi cancelado, cancelou a subtarefa ou mandou outra instrução a ela |

- **Não criam entrega** a revisão automática, o reenvio e a mensagem do usuário à subtarefa, nem as tarefas de
  um [terminal](../guias/conexoes.md). Se o usuário fala com uma subtarefa cuja entrega ainda não saiu, a mesma
  entrega espera ela assentar de novo.
- **Com quem a invocou trabalhando** na sessão viva, a entrega entra no turno dele, com os avisos e achados
  ([quando cada um chega](../guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho)). O turno que acaba sem lê-la a devolve a
  `ready`.
- O turno de entrega leva até 10 de uma vez, sem esperar as irmãs e antes da fila do usuário. Não disputa vaga
  nem refaz a espera por outra tarefa, mas respeita o projeto pausado. No log ele é um evento `delivery`, e não
  uma mensagem do usuário.
- **Retida** (`held`): sem sessão, worktree encerrada ou CLI ausente. A tarefa fica
  `blocked`, e `POST /api/tasks/{id}/deliveries/retry` tenta de novo. Se quem invocou falhou, a entrega sai
  sozinha no fim do próximo turno dele que acabar bem.
- **Subtarefa cancelada pelo usuário** é entregue com o aviso de não a recriar; cancelada por uma
  dependência, com o motivo; apagada, com o motivo.
- **Ao menos uma vez:** se o daemon cai antes de a CLI confirmar, a entrega volta a `ready`, e o texto leva o
  id para o agent reconhecer a repetição.
- Quem está em `waiting` ou `blocked` só **assenta** quando a última entrega fecha. A revisão automática, o
  `after`, o webhook e a declaração do item planejado esperam por isso; a declaração vale nos turnos abertos por
  entregas e deixa de valer com uma mensagem nova do usuário.

## Interrompidas na subida do daemon

Os processos das CLIs não continuam sem o daemon: ao desligar, ele os encerra. Numa queda (falta de memória,
`kill -9`), o Windows os leva junto; no Linux eles seguem trabalhando sozinhos, sem ninguém ouvindo. Na subida
seguinte (só de um daemon que conseguiu a porta e a [trava do banco](armazenamento.md#um-daemon-por-banco); um
segundo daemon não mexe em nada):

- Antes de tudo, o daemon encerra as CLIs que sobraram da queda (`SIGTERM`, e `SIGKILL` depois de 5 s). Se elas
  ficassem, a tarefa continuaria com duas CLIs na mesma sessão e na mesma pasta. O que a CLI fez até ali está nos
  arquivos e no histórico dela, e o passo em andamento se perde.
- Tudo o que estava `running` ou `queued` vira `failed` com o resumo "interrompida: o daemon foi
  reiniciado". As que já tinham sessão ficam marcadas como `interrupted`: dá para continuar a conversa
  de onde parou.
- A exceção são as que **nunca abriram a CLI**: as agendadas voltam a esperar o horário, e as subtarefas e as
  tarefas dos terminais voltam à fila, na mesma ordem (`resume_scheduled`). A que já tinha recebido outra mensagem
  não volta: o que sairia é o pedido original.
- A que estava aberta no terminal volta a `completed`, e a mensagem que esperava ele fechar é enviada.
- Com `AV_RESUME_INTERRUPTED` ligado, o daemon continua sozinho, uma vez, as tarefas **do usuário**
  interrompidas que têm sessão, mandando pela sessão a mensagem "A execução anterior foi interrompida
  (o orquestrador reiniciou). Continue de onde parou." As subtarefas ficam a cargo de quem as delegou.
- As entregas em `sending` voltam a `ready`, e o que está pronto é entregue. Uma subtarefa interrompida é
  entregue como falha, com a última resposta que ela já tinha dado, marcada como possivelmente parcial (o resumo dela continua
  "interrompida"); um pai interrompido retém as dele até o próximo turno que acabar bem.

## Campos do usuário

`pinned` (fixada), `notes` (anotações, que não vão para o agent), `labels` (etiquetas), `meta`, `title`
(nome dado pelo usuário), `queue` (fila da conversa), `suggestions` e `wrap_up` (as [sugestões e o resumo](../guias/app/tarefa.md#sugestões-do-agent) do agent), `source` (item de origem), `related` (itens de referência), `commented_at` (comentou na origem), `dismissed_plan` (plano do agent dispensado na conversa) e `closed_at` (concluída pelo
usuário) são do usuário e podem mudar enquanto a tarefa roda. `closed_at` não muda o estado: pedido durante o
trabalho, vale se ele acabar em `completed`; um turno novo o limpa.

`meta` é um mapa pequeno de textos para quem automatiza (um cliente da API, um plugin): até 20 chaves, cada
chave com 1 a 64 bytes de `[a-z0-9._-]` e um ponto que separa o namespace do resto (`workflow.step`), cada
valor com até 1024 bytes. `Manager::set_meta` grava (`Some`) e apaga (`None`) chaves; com um namespace
(`Some("workflow")`) só mexe nas chaves `workflow.*`, e sem namespace (o usuário) mexe em todas. O reenvio
copia o `meta`; subtarefas, revisão e repetição diária nascem sem. A lista filtra por pares `chave = valor`
(todos precisam bater; `Manager::list_tasks_with_meta`).

As mudanças de estado de toda tarefa também ficam no [feed de mudanças](armazenamento.md#feed-de-mudanças).
 Cada lado grava só o que é seu, numa transação:

- o usuário (`annotate`, promover um chat) lê a tarefa do banco, muda esses campos e grava
  (`Store::update_task`), então o estado e o custo nunca voltam para uma cópia antiga;
- o `Runner` e as ações de worktree gravam o andamento e mantêm esses campos (e a marca de chat) como
  estão no banco (`Store::save_task_state`), para o fim da tarefa não apagar o que foi marcado durante a
  execução.

## Chats

Uma conversa aberta no [Chat](../guias/app/chat.md) ou no painel inferior é uma tarefa com `chat: true`: tem o mesmo ciclo, custo, busca e
continuação. A API só a põe nas listas, nas contagens e no CSV quando o filtro pede (`chat`), e a CLI não pede. O app pede,
e por isso os chats do usuário aparecem no [quadro](../guias/app/quadro.md#chats) com as tarefas.
**Virar tarefa** (`POST /api/tasks/{id}/promote`) desliga a marca.

## Limpeza

Apagar uma tarefa parada apaga junto as subtarefas, o histórico e a worktree que ainda estiver aberta
(o que não foi mesclado se perde). Tarefas rodando nunca são apagadas. A limpeza por idade
(**Configurações → Manutenção**, `av prune`, ou sozinha com `AV_PRUNE_DAYS`) apaga as tarefas do usuário
encerradas há mais de N dias; as em `review` só entram se você pedir (a automática nunca as
apaga). Depois de apagar, a limpeza [devolve o espaço ao disco](armazenamento.md#espaço-em-disco). Ver
[Worktrees](worktrees.md#limpeza).

## Eventos

O log de uma tarefa é uma sequência de eventos (`EventKind`), numerados por `seq` e só de inserção (a [retenção do detalhe](armazenamento.md#espaço-em-disco), se ligada, encurta os antigos): a
instrução enviada (`user_message`), a sessão aberta, o texto e o raciocínio do agent, as chamadas de
ferramenta e os resultados, o `result` do fim de cada turno, o stderr, as linhas que o adapter não
entendeu (`raw`) e os erros. A lista com os campos de cada tipo está em
[WebSocket](../referencia/websocket.md#task_event).

`rate_limit` (limites do plano informados pela CLI) também sai do adapter, mas não entra no log: vira o
estado de limites do agent ([Custos e limites](custos-e-limites.md#limites-do-plano)).
