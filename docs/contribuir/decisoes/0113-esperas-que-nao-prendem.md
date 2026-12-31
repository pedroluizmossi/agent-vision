# 0113. Um comando esquecido não prende quem espera

- **Estado:** a **fase 1 foi aceita e implementada** (`manager/watches.rs`, `manager/runner.rs`, `manager/deliveries.rs` e
  `orchestration.rs`, em `crates/core/src`). As **fases 2 e 3 seguem como proposta**: não foram aceitas e nada delas existe.
- **Data:** 2026-12-31
- Completa a [0061](0061-conversa-com-comando-rodando.md), a [0079](0079-esperas-por-tarefas-de-fora.md), a
  [0093](0093-avisos-no-meio-do-turno.md) e a [0107](0107-ci-e-workflow-tambem-acordam.md). Os números e a reprodução estão na
  [medição das esperas](../medicao-das-esperas.md).

O contexto e as tabelas descrevem o código de antes da fase 1, com as linhas da época.

## Contexto

O receio é um agent ficar parado porque outro, já pronto, continua "trabalhando" por causa de um `watch` do CI ou de um servidor. A
regra de hoje: a tarefa que respondeu e deixou um comando em segundo plano segue `running`, com `waiting = background`, até ele acabar ou
até `AV_LIVE_BACKGROUND_SECS` (2 h 30 min) (`manager/runner.rs:1606`). Entrega ao pai, revisão automática, `after`, passo de workflow
e aviso de `watch` saem do assentamento (`manager/deliveries.rs:173`), então esperam junto.

O que a medição de 30 dias mostrou:

- **Pausas depois de responder: 23,74 h**, com 10,37 h de CI e 9,15 h de servidor. Em subtarefas, só 0,13 h.
- **Entregas ao pai atrasadas por isso: 8 de 264, com 7,5 minutos ao todo.** O caso temido é possível, mas foi raro.
- **CI em primeiro plano: 8,6 h**, quase tudo com o agent preso no meio do turno. Só 0,1 h em subtarefas.
- **O prazo de 2 h 30 min venceu 2 vezes**, as duas por servidor.

A reprodução achou três defeitos que a leitura não mostrava:

1. **Quem chamou `watch` e deixou um servidor não é avisado.** O aviso só sai com a conversa parada (`manager/watches.rs:569`), e o servidor
   a mantém `running`. A mensagem do usuário e o resultado de uma subtarefa já entram nessa pausa (`Runner::pull_queue`); o aviso, não.
2. **O prazo recomeça quando a lista esvazia** (`manager/runner.rs:1512`). Um comando curto que se renova nunca o alcança. No
   histórico isso não chegou a acontecer.
3. **Uma queda do daemon troca a resposta pronta por "interrompida"** (`manager/mod.rs:836`), e é isso que o pai recebe. Se o pai
   também rodava, ele cai junto, e a entrega fica retida até um turno dele acabar bem (`manager/deliveries.rs:342`).

## Quem espera o quê

"Segura" diz se quem espera ocupa um processo e uma vaga. Uma subtarefa em pausa também ocupa: uma das 10 vagas da árvore e uma das 10
sessões vivas. Nenhuma espera gasta tokens enquanto corre; cada aviso que abre um turno gasta um.

| Quem espera | O quê e por onde | Segura? | Prazo | Quando vence |
| --- | --- | --- | --- | --- |
| Usuário | a conversa em pausa: a mensagem entra (`runner.rs:1763`) | não | — | — |
| Usuário | um comando em primeiro plano: a mensagem espera por ele ([0073](0073-mensagem-entra-no-turno.md)) | sim | o da CLI | o comando é encerrado |
| Assistente | `task_message`: recusado com a tarefa rodando; o PR #383 o põe na fila | não | — | — |
| Pai | entrega, ao assentar (`deliveries.rs:173`) | não: fica `waiting` | o da pausa da filha, 2 h 30 min | a filha assenta com o que respondeu |
| Pai | `wait` (`orchestration.rs:477`) | processo sim, vaga não (`delegation.rs:242`) | 120 s, até 300 s | volta com `tasks` vazia |
| Sessão do terminal | `wait` | a sessão dela | 50 s (`orchestration.rs:45`) | volta com `tasks` vazia |
| Irmã | nada: só recebe avisos ([0094](0094-pai-e-irmas-no-meio-do-turno.md)) | não | — | — |
| Conversa | `watch` de tarefa, workflow ou PR (`watches.rs:195`) | não | 1 dia, até 7 (`watches.rs:47`) | é avisada do prazo |
| Conversa | `service_watch`, a queda de um serviço | não | 1 dia, até 7 | é avisada do prazo |
| Revisão automática | o assentamento (`deliveries.rs:180`) | não | o da pausa | começa |
| Mesclar, descartar | a tarefa assentada (`projects.rs:366`) | não | — | recusa na hora |
| Tarefa encadeada | `after` (`runner.rs:875`) | não | nenhum próprio | cancela se a anterior falhar |
| Passo de workflow | a tarefa do passo (`deliveries.rs:186`) | a tarefa, sim | `limits.max_duration`, se houver (`run.rs:152`) | a execução falha |
| Agendamento | a execução anterior, com `skip_if_running` (`manager/schedules.rs:21`) | não | — | pula o disparo |
| Bot | eventos de PR, CI e tarefas ([0107](0107-ci-e-workflow-tambem-acordam.md)) | não | — | — |
| Plano coordenado | a execução do item; a supervisão decide no fim do turno | a executora, sim | `work_timeout_secs`, desligado | — |
| Tarefa na fila | vaga na árvore, 10 (`mod.rs:626`), ou no projeto, sem limite (`mod.rs:636`) | não | nenhum | — |
| Agent | pergunta no meio do turno | sim | 30 min (`mod.rs:645`) | segue sem resposta |
| Agent | pergunta no fim do turno (`asking`) | não | nenhum | espera a resposta |
| Conversa | a volta do limite do plano ([0106](0106-continuar-depois-do-limite-do-plano.md)) | não | até 3 retomadas (`limit_resume.rs:27`) | fica em falha |

## Onde trava

| Caso | O que acontece | Resultado |
| --- | --- | --- |
| Comando em primeiro plano | o turno não acaba | demora, com o prazo da CLI |
| Comando em segundo plano que acaba | assenta depois dele | demora |
| Servidor | assenta no prazo | trava com prazo: 2 h 30 min |
| Servidor no Oh My Pi | o turno segue aberto e esse prazo não conta (`runner.rs:1449`; só lido) | **trava sem prazo** |
| Comando que se renova | cada lista vazia zera o prazo | **trava sem prazo** |
| Script do Code Mode | o agent responde, mas o turno segue aberto | demora, com o prazo da CLI |
| Subagente da CLI em segundo plano | como um comando | demora, com o mesmo prazo |
| `watch` com servidor de pé em quem espera | o aviso fica pronto e não sai | trava com prazo: 2 h 30 min |
| Pergunta no fim do turno | quem delegou recebe e responde; `after` espera | **sem prazo**, por decisão |
| Limite do provedor | a tarefa falha, e o pai recebe a falha | não trava |
| Daemon reiniciado, pai parado | a filha vira falha, e o pai é avisado | não trava, mas perde a resposta |
| Daemon reiniciado, pai rodando | os dois falham, e a entrega fica retida | **sem prazo**, até o pai voltar a trabalhar |
| Duas conversas que se esperam | a segunda é recusada (`store/watches.rs:256`) | não trava |
| Três ou mais em círculo | cada uma encerra o turno; 10 avisos seguidos param o laço (`watches.rs:51`) | não trava |
| Três níveis de delegação | todos esperam o mais fundo | o prazo do mais fundo |

## O que os agents liam antes da fase 1

| Texto | Quem recebe | Falta ou contradição |
| --- | --- | --- |
| `SUBTASK_GUIDE` (`adapters/mod.rs:607`) | subtarefa | não diz que um comando vivo segura a entrega, nem o que fazer com o CI |
| `PARENT_INSTRUCTIONS` (`orchestration.rs:1124`) | subtarefa | idem |
| `SERVICE_INSTRUCTIONS` (`orchestration.rs:1115`) | toda tarefa com serviços | manda usar `service_watch`, que a subtarefa não recebe |
| `WATCH_INSTRUCTIONS` (`orchestration.rs:1015`) | conversa | não diz para não deixar um servidor junto, nem o que fazer com `gh run watch` |
| `INSTRUCTIONS` (`orchestration.rs:26`) | quem delega | não diz que uma subtarefa `running` pode já ter respondido |
| Skill embutida (`agent_vision_skill.md:44`) | sessão do terminal | trata do servidor; não fala de CI |

Por CLI: o Claude Code e o Antigravity voltam a falar quando o comando acaba; no Codex, o último comando da lista só assenta
(`adapters/live.rs:346`). O Oh My Pi mantém o turno aberto e não deixa parar só um comando. O Antigravity solta sozinho o que passa de
10 segundos, então ali pedir "não deixe em segundo plano" não adianta: a orientação precisa ser "não termine antes dele".

## Desenhos comparados

A base é 32 h: as 23,74 h de pausa mais as 8,6 h de CI em primeiro plano, sem contar duas vezes 0,26 h. "Evitaria" é um teto: supõe que o
agent sempre siga o caminho novo. Nem toda essa hora foi prejuízo: em muitas o usuário testava o servidor.

| Desenho | Evitaria em 30 dias | O que quebra | Laço e custo | Tamanho |
| --- | --- | --- | --- | --- |
| **a.** Entregar a resposta como parcial | 0,13 h | em 7 das 7 subtarefas concluídas, a parcial era "estou rodando os testes" | um turno do pai a mais por entrega | grande |
| **b.** A subtarefa termina e passa a espera do CI | até 0,1 h | nada; depende de o agent seguir | nenhum | pequeno (texto) |
| **c.** `watch` na subtarefa, sem segurar a entrega | até 0,1 h | o que ela fizer depois ninguém lê: a razão da 0079 | um turno a mais | médio |
| **d.** Reconhecer o comando e orientar | até 7,7 h, com um alvo novo no `watch` | reconhecer por texto erra | nenhum | médio |
| **e.** Prazo menor, por tipo | com 30 min só para servidor, 6,2 h, ou 3,4 h se a mensagem do usuário o renovar | 49 de 70 pausas de servidor acabaram com o usuário voltando a falar: derruba parte do que ele testa | nenhum | pequeno |
| **f.** Mostrar "respondeu, falta um comando" | 0 h por si | nada | nenhum | pequeno |
| **g.** O servidor não segura a conversa raiz | até 9,2 h | a CLI fecha por ociosidade em 10 min e levaria o servidor junto | nenhum | grande |
| **h.** O aviso do `watch` entra na pausa | 0 h no histórico; fecha o defeito 1 | o teto de 10 avisos seguidos conta por turno (`store/watches.rs:378`), e na pausa o turno é o mesmo: a conta precisa mudar | uma resposta por aviso | pequeno |

**Sobre a entrega parcial (a).** A 0079 estava certa, e agora há número: antes da pausa as subtarefas tinham escrito de 80 a 221
caracteres; depois, de 8.899 a 17.431. Quando o comando acaba, a CLI volta a falar, e a resposta seguinte exigiria uma segunda entrega, mas
`task_deliveries` aceita uma linha por turno da filha. A revisão e a mescla leriam uma worktree ainda em mudança. O valor da
ideia, saber o que a filha já disse, vem de **f** sem abrir turno.

**Tarefas em andamento.** Nenhum dos recomendados muda o banco. Textos novos valem na próxima abertura da CLI. **a** e **c** precisariam de migração ou de um estado novo.

## Decisão

**A espera continua ligada ao fim real do trabalho, mas nenhum comando esquecido a prende em silêncio.**

### Fase 1, aceita: os defeitos e o que se vê

1. O aviso do `watch` entra na conversa que só espera o segundo plano, com as travas da entrega de uma subtarefa (**h**). Ele não entra
   se a resposta terminou numa pergunta. O teto de 10 conta mensagens de aviso, e não turnos: os que vão juntos contam como um, e uma
   mensagem do usuário, também no meio do turno, recomeça a conta. O banco não muda: `woken` passou de marca a número da mensagem.
2. Depois de uma queda, a entrega ao pai leva também a última resposta da filha, marcada como possivelmente parcial. O resumo continua
   "interrompida", porque é por ele que o workflow reconhece a queda. A resposta sai do log, na hora de entregar, e o `wait` e o
   `result` a trazem em `partial_answer`.
3. `wait` e `result` dizem quando a subtarefa já respondeu e só falta um comando, qual é e há quanto tempo, com a nota de que a resposta
   pode mudar (**f**), em `only_waits`. A resposta parcial não vira entrega.
4. A subtarefa lê que um comando vivo segura a entrega: não vigiar CI nem deixar servidor; terminar dizendo o que falta conferir (**b**).
   No Antigravity, que solta sozinho o comando demorado, a orientação é não terminar antes dele. Quem usa `watch` lê que é para
   encerrar o turno, e `service_watch` sai do texto de quem não o recebe.

### Fases 2 e 3, só propostas

**Fase 2, o CI que não é de um PR:** o `watch` aceita um commit ou uma branch, pela capacidade `links` do provedor (**d**). Mira até 7,7 h
de `gh run watch`.

**Fase 3, o servidor e o prazo:** ao fim da resposta com um servidor vivo, a conversa oferece torná-lo um serviço ou parar. O prazo passa a somar
só o tempo quieto, sem recomeçar com a lista vazia, e vale também no Oh My Pi. Contar desde a primeira pausa seria errado: um
teste novo, depois de horas de trabalho, cairia na hora. Numa subtarefa, o prazo é próprio e menor. Só depois, se ainda pesar, **g**.

O menor conjunto que resolve a maior parte do tempo medido é o `watch` de PR, que já existe (até 10,4 h), mais a fase 2 (até 7,7 h): 18 das
32 h. As 9,2 h de servidor dependem de quantos virariam serviço, o que o histórico não diz. A fase 1 quase não reduz horas. Ela vem primeiro
porque é pequena e fecha as travas silenciosas.

## Consequências

- Cada aviso que entra na pausa gasta uma resposta, com o comando ainda vivo.
- Com a fase 2, o tempo de CI não diminui: a sessão é que deixa de ficar presa enquanto ele roda.
- Uma subtarefa que termina sem esperar o CI passa a conferência a quem delegou, que gasta um turno para isso.
- Com a fase 3, um comando que se renova sozinho passa a ser encerrado depois de 2 h 30 min de espera somada.
- O tempo das subtarefas continua nos testes em primeiro plano (27,9 h em 30 dias). Esta proposta não muda isso.

## O que falta decidir

Tudo isto é das fases 2 e 3:

- Se elas valem o custo, e em que ordem.
- O prazo do segundo plano numa subtarefa (sugestão: 30 minutos).
- Se o servidor deixado por uma conversa deve sobreviver a ela.
