# 0112. O app abre o daemon num processo próprio

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

O app subia o daemon dentro do próprio processo ([ADR 0001](0001-daemon-dono-dos-processos.md)). Fechar a janela, uma queda do Chromium ou uma atualização
paravam todos os agents. Para evitar isso, era preciso conhecer o `av daemon` e lembrar de subi-lo antes de abrir o app.

## Decisão

1. **O app abre o daemon num processo próprio e se conecta a ele como a qualquer outro.** É o mesmo executável, sem a janela
   (`agent-vision-app daemon`): a versão é a do app que o abriu, e não há outro arquivo para instalar, assinar e atualizar.
2. **No Linux, quem o segura é o systemd do usuário**, numa unidade temporária. Um processo solto ficaria no cgroup do app, e quem encerra o cgroup inteiro,
   como o systemd-oomd na falta de memória, levaria os dois. A unidade também volta depois de uma queda. Sem systemd, e no Windows, ele é um processo solto,
   e a janela o abre de novo.
3. **Fechar a janela é uma escolha.** Com algo rodando ou programado, o app pergunta se os agents continuam ou se tudo para, e a resposta pode virar
   preferência. Sem nada, o daemon encerra junto, para não ficar um processo à toa.
4. **O app só encerra, reabre e troca o daemon que ele abriu** (`started_by` em `GET /api/health`). O de `av daemon`, o da CLI e o de uma unidade do usuário são
   de quem os subiu.
5. **Queda e pedido são coisas diferentes.** O daemon que para a pedido se despede no WebSocket com o código 1001. Só o que caiu é aberto de novo sem um clique.
6. **Depois de uma atualização, o app troca de versão na hora, e o daemon quando nada estiver rodando.** No Windows, o instalador troca o executável que o
   daemon usa, e ele para antes.
7. **O embutido vira reserva.** Entra quando o processo próprio não abre, e com `AV_EMBEDDED_DAEMON=1`, que o `pnpm tauri` define: em desenvolvimento, a janela
   nova falaria com o daemon do código antigo.
8. **A CLI continua com um processo solto.** O systemd do usuário encerra tudo no fim da última sessão, e uma tarefa pedida por SSH pararia com a conexão.

## Alternativas descartadas

- **Um serviço instalado, de pé desde o login:** gastaria memória de quem não pediu, e o arquivo da unidade apontaria para um AppImage que pode mudar de lugar.
  Quem quer isso cria uma unidade com o `av daemon`, e o app se conecta a ela.
- **Levar o `av` no pacote do app:** mais um executável para assinar, que poderia ficar numa versão diferente da do app.
  Revista na [ADR 0119](0119-o-app-traz-o-av.md): o `av` vai no pacote, mas o daemon continua sendo o executável do app.
- **Só esconder a janela, com o daemon dentro do app:** uma queda do Chromium ainda o levaria, e o app inteiro continuaria na memória. **Fechar para a
  bandeja** existe como opção, para reabrir na hora.
- **Um processo guardião por tarefa, para a CLI sobreviver também à queda do daemon:** é outro problema, com o protocolo de cada CLI no meio. Fora do app, o
  daemon tem menos motivos para cair.

## Consequências

- Fechar ou perder a janela não interrompe mais nada. A queda do próprio daemon ainda interrompe as tarefas, que podem continuar pela sessão na subida seguinte.
- Os agents podem trabalhar, e gastar, sem uma janela aberta. A pergunta ao fechar conta o que continua, e a aba **Sistema** diz quem abriu o daemon.
- Por um tempo, o app fala com um daemon uma versão atrás. A interface precisa aceitar que uma rota ou um campo novo ainda não exista nele.
- As variáveis `AV_*` do daemon são as do app que o abriu. Reabrir só a janela não as relê.
- Nada sobe o daemon no login: um agendamento só roda depois que o app ou o `av daemon` abrir.
- No AppImage, o daemon roda da montagem do app, que fica de pé enquanto alguém a usa. Se ele cair com a janela fechada, a montagem pode sumir, e aí ele só
  volta quando o app abrir.
