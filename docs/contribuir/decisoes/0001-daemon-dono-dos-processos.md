# 0001. O daemon é o dono dos processos

- **Estado:** aceita
- **Data:** 2026-11-23 (commit `ea1c1b6`, primeira versão)

## Contexto

Uma tarefa de agent pode levar minutos ou horas, e o agent-vision tem mais de um cliente: a CLI `av`,
o app desktop e a mesma UI no navegador. Se cada cliente abrisse as CLIs dos agents, fechar a janela ou
o terminal mataria o trabalho em andamento, e dois clientes não enxergariam as mesmas tarefas.

## Decisão

Um processo só, o daemon (`av-daemon`), executa as tarefas, os terminais e os serviços e guarda o
estado. A CLI e o app são clientes dele, por HTTP e WebSocket.

## Consequências

- Fechar a CLI ou a UI não interrompe os agents. A CLI sobe o daemon em segundo plano quando nenhum
  responde.
- O app desktop usa um daemon que já esteja rodando ou sobe um embutido. O embutido é a exceção: termina
  com o app, que pergunta antes de fechar se ainda houver tarefas ou serviços nele e, ao sair, para os
  serviços pelo grupo de processos. *Desde a [0112](0112-o-app-abre-o-daemon-num-processo-proprio.md), o app abre
  o daemon num processo próprio, e o embutido é só a reserva.*
- Se o daemon cair, os processos das CLIs morrem com ele; na subida seguinte, as tarefas que rodavam
  viram falha marcada como interrompida e podem continuar pela sessão
  ([Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon)). *No Linux, uma
  queda (`kill -9`) as deixa rodando, e a subida seguinte as encerra antes de continuar as tarefas.*
- O daemon executa processos com acesso ao disco, então a superfície HTTP é travada: só `127.0.0.1`,
  `Host` local e `Origin` numa lista permitida. Essas checagens não devem ser afrouxadas
  ([Segurança](../../conceitos/seguranca.md)).
- Os processos rodam em grupos próprios e são encerrados por sinais Unix (`SIGTERM`, depois
  `SIGKILL`); por isso o daemon não roda no Windows, só dentro do WSL2
  ([0012](0012-linux-e-windows-pelo-wsl2.md)). *Hoje o Windows é nativo, com um Job Object por processo no
  lugar do grupo: ver [0027](0027-linux-e-windows-nativos.md).*
- Todo estado que a UI mostra vem do daemon ([ADR 0009](0009-websocket-so-atualiza-o-cache.md)).
