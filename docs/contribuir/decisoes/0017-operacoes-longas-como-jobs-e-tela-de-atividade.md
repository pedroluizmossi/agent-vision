# 0017. Operações longas como jobs do daemon, e uma tela de Atividade

> Registro histórico. As referências ao diário e à revisão automática de documentação foram superadas.

- **Estado:** aceita e implementada (branch `feat/jobs-e-atividade`: `crates/core/src/jobs.rs`,
  `crates/daemon/src/routes/jobs.rs`, `app/src/lib/jobs.ts`; uso em [Atividade](../../guias/app/atividade.md))
- **Data:** 2026-11-29 (antes da implementação); revista no mesmo dia, na implementação: as travas que
  ficam, quem cancela, a conferência antes do job e as configurações do app

## Contexto

O daemon roda quatro tipos de trabalho que o usuário não vê acontecer:

| Tipo | Exemplos | Estado hoje |
| --- | --- | --- |
| Tarefas de agent | tarefas e subtarefas | ciclo completo no banco (`Task`, feed `task_changes`), no quadro e no mural |
| Processos de vida longa | serviços (`service.rs`), terminais PTY | estado em memória (`ServiceStatus`), cada um na própria janela |
| Operações finitas pedidas pelo usuário | resumo e panorama do diário, atualizar benchmarks, varrer sessões, recalcular o histórico de uso | **requisição HTTP síncrona**, sem estado fora dela |
| Seguidores internos | webhook, sincronização do backlog (`work_sync`), narração ao vivo, retenção das falas, host de plugins, processos stdio MCP | cada um com o seu laço, sem pedido do usuário |

Os dois primeiros tipos já têm estado visível. O quarto não depende do usuário. O problema está no
terceiro:

- **Nada mostra o que está rodando.** O resumo de uma tarefa (`POST /api/journal/summaries`) roda dentro da
  requisição, que pode levar minutos (vários trechos, cada um uma chamada ao modelo). O único sinal é o
  `isPending` do `useMutation` no `SummaryPanel`. Se o usuário sai da tela, o componente desmonta, o
  aviso de término não aparece e nada no app diz que o resumo segue rodando.
- **A conexão é dona do trabalho.** Quando o cliente fecha a conexão, o axum descarta o handler e o resumo
  para no meio. A chamada ao modelo que estava em andamento é cobrada e a resposta, perdida. Isso
  contraria a [0001](0001-daemon-dono-dos-processos.md): fechar o app não devia encerrar o que o daemon
  começou.
- **Cada operação inventou a própria trava.** `Summarizer.running` (um resumo por origem),
  `Inner.scan_lock` (uma varredura de sessões por vez) e `Benchmarks.refreshing` (uma consulta por vez)
  resolvem o mesmo problema de três jeitos, e nenhum deles é visível pela API.
- Disparar vários resumos de uma vez funciona no daemon (as travas são por origem), mas no app não há
  onde acompanhar, cancelar ou ver qual falhou.

## Decisão

**Uma operação finita pedida pelo usuário que pode passar de alguns segundos, custa dinheiro ou deve
continuar sem a tela aberta vira um *job*: o daemon a registra, roda em segundo plano, publica o
andamento no barramento e responde ao pedido na hora. O app ganha a janela Atividade, que mostra os jobs
ao lado das tarefas, dos serviços e dos terminais que estão rodando, cada um lido da própria fonte.**

### O que é job e o que não é

É job a operação que **o usuário pediu**, que **termina sozinha** e que cumpre ao menos um dos critérios:

- pode passar de alguns segundos;
- custa dinheiro ou cota (chamada a modelo, API externa com limite);
- o usuário espera que ela continue se trocar de tela ou fechar o app.

Os primeiros jobs são o resumo e o panorama do diário, a atualização dos benchmarks, a varredura de
sessões (`POST /api/sessions/scan`) e o recálculo do histórico de uso (`POST /api/stats/usage/recalculate`).
Importar e exportar configuração, importar skill e o merge de worktree são locais e curtos e ficam
síncronos. Se algum deles passar a demorar, vira job sem precisar de outra decisão.

**Não viram job:**

- **Tarefas**, porque já têm estado durável e ciclo próprio. Duplicar isso num job criaria dois donos para
  o mesmo estado.
- **Serviços e terminais**, porque não terminam sozinhos e já têm estado e janela.
- **Seguidores internos**, porque o usuário não os pediu. Quando um deles falha, a falha aparece na aba
  Sistema, não na Atividade.

### O registro de jobs

- Fica no core (`Manager`), ao lado do barramento. O core continua sem rede
  ([0005](0005-core-sem-rede.md)): o registro só guarda estado e roda o trabalho que recebe, e o trabalho
  com rede (diário, benchmarks) é escrito no daemon.
- Um job tem `id`, `kind` (texto, como `journal.summary`), o alvo (`target`, texto), o estado (`running`,
  `done`, `failed`, `cancelled`), as datas, o progresso opcional (`step`, `total` e um rótulo curto), o
  custo até o momento, a mensagem de erro e **uma referência ao resultado** (o id da entrada do diário, por
  exemplo). O resultado continua onde sempre esteve (diário, cache dos benchmarks, histórico de uso), e o job só aponta
  para ele.
- **A rota confere o pedido antes de abrir o job.** O erro comum (nada a resumir, projeto que recusa o
  provedor, chave dos benchmarks não configurada) volta na hora, como `400`, em vez de virar um job que
  falha logo. O que só se descobre rodando (o modelo caiu, a API recusou a chave) fica no `error` do job.
- **No máximo um job por `kind` e `target` em andamento.** Pedir de novo devolve o job que já está rodando
  em vez de erro (o resumo respondia `409`). Essa regra substitui a trava dos benchmarks (`refreshing`).
  Duas travas continuam, porque protegem caminhos que não passam pela rota:
  - `Inner.scan_lock`, que o indexador automático das sessões também usa;
  - `Summarizer.running`, que impede um resumo pedido à parte de rodar junto com o mesmo resumo feito
    dentro de um panorama (que não abre um job para cada origem).
- **Cancelar é cooperativo.** O job recebe um sinal de cancelamento e para no próximo ponto seguro que o
  `kind` define (o resumo para entre trechos, e os trechos prontos ficam guardados). Um `kind` sem ponto
  seguro não aceita cancelamento, e a API diz isso.
- **O estado fica só na memória.** Os jobs terminados são mantidos por um tempo, com um limite de
  quantidade, para a Atividade mostrar o que terminou ou falhou há pouco. Reiniciar o daemon perde os jobs
  em andamento, mas o efeito deles já é durável no lugar de cada um (os trechos de um resumo, por
  exemplo). Gravar jobs no banco fica para outra decisão, se o histórico de falhas fizer falta.

### API e barramento

- A rota que inicia a operação passa a responder `202` com o job, e não com o resultado. O cliente
  acompanha pelo barramento ou por `GET /api/jobs/{id}`.
- `GET /api/jobs` lista os jobs em andamento e os terminados recentes. `POST /api/jobs/{id}/cancel`
  cancela.
- O barramento ganha `JobChanged(Job)`, publicado a cada mudança de estado ou de progresso, com um
  intervalo mínimo entre as mensagens de progresso de um mesmo job.
- **Cada job leva o escopo exigido para vê-lo** (`Job::scope`, fora do JSON; vazio é só do token mestre).
  `GET /api/jobs`, `GET /api/jobs/{id}` e o barramento filtram por ele: as duas rotas entram na tabela de
  escopos com `events:read`, e um token ou plugin nunca vê um job que a rota de origem não deixaria ele
  iniciar. Os jobs de hoje (diário, benchmarks, sessões, uso) são todos só do token mestre.
- **Cancelar é só do token mestre** (`POST /api/jobs/{id}/cancel` fica fora da tabela de escopos). Abrir o
  cancelamento a outros tokens fica para quando houver um job iniciado por eles.

### No app

- Os jobs vêm de uma consulta do TanStack Query, e o `JobChanged` só atualiza o cache
  ([0009](0009-websocket-so-atualiza-o-cache.md)).
- **A janela Atividade** (`TOOL_WINDOWS`) junta, em seções, os jobs, as tarefas rodando ou na fila, os
  serviços ativos e os terminais abertos. Cada seção lê a consulta que já existe para aquela fonte: a
  Atividade não guarda estado próprio e não copia tarefas nem serviços para dentro dos jobs. Um item leva à
  tela dele (a tarefa, a janela Serviços, a entrada do diário).
- Um botão no cabeçalho mostra quantos itens estão rodando (jobs, tarefas e serviços) e abre a Atividade.
- **O aviso de término sai do cache, não do componente que pediu.** A transição de um job para `done` ou
  `failed` no cache dispara o toast, esteja a tela de origem aberta ou não.
- Um componente que mostra o andamento de um job (o `SummaryPanel`, por exemplo) procura o job em
  andamento para o seu alvo no cache, em vez de depender do `isPending` da mutação. Assim, ao voltar
  para a tela, ele ainda mostra que o resumo está rodando, e mostra o motivo se o último falhou.
- **Configurações**, todas preferências do app:

  | Opção | Padrão |
  | --- | --- |
  | Botão de atividade no cabeçalho | ligado |
  | Jobs em segundo plano no mural Ao vivo (uma faixa acima dos cartões) | ligado |
  | Jobs em segundo plano na barra lateral (acima dos projetos, só enquanto rodam) | desligado |
  | Avisar quando um job em segundo plano terminar (concluído ou com falha, pelo canal das notificações) | ligado |

  A janela Atividade continua disponível pela paleta e por `Alt+6` com o botão desligado.

## Consequências

- Fechar o app ou trocar de tela não interrompe mais um resumo, e o usuário vê o que está rodando, o
  progresso, o custo e o que falhou num lugar só.
- Uma operação longa nova não precisa inventar trava própria: basta abrir um job com um `kind`. A trava dos
  benchmarks saiu; as do indexador de sessões e do resumo ficam pelos motivos acima.
- **Muda o contrato das rotas migradas.** `POST /api/journal/summaries`, `/overviews`,
  `/api/benchmarks/refresh`, `/api/sessions/scan` e `/api/stats/usage/recalculate` passam a responder
  `202` com o job. O app e os testes do daemon que esperavam o resultado na resposta mudaram junto (a CLI
  não usa essas rotas), e o `docs/referencia/api-rest.md` também.
- A [0014](0014-diario-falas-gravadas-e-resumos-sob-demanda.md) continua valendo: resumo e panorama só
  rodam por pedido, depois da estimativa. Virar job muda só quem segura a execução (o daemon, e não a
  conexão), sem criar trabalho que o usuário não pediu.
- Reiniciar o daemon no meio de um job perde o andamento sem aviso posterior. Isso é aceito enquanto o
  estado for só da memória, porque o resultado parcial, quando existe, já foi gravado.
- O tipo `Job` é gerado pelo ts-rs ([0003](0003-tipos-typescript-gerados-com-ts-rs.md)) e entra nas
  fixtures do app.
- Jobs iniciados por plugins e um comando `av jobs` na CLI ficam para depois. O registro não impede
  nenhum dos dois.
