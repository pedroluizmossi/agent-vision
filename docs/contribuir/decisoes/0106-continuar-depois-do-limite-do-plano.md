# 0106. A conversa parada no limite do plano pode continuar sozinha

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Quando o limite do plano acaba no meio de um trabalho, a tarefa falha e espera o usuário voltar. Muitas vezes o limite renova de madrugada, e o
trabalho só anda de manhã. A tentativa automática (`auto_retry`) não resolve: ela espera segundos, e abre **outra** tarefa, sem a conversa.

As CLIs informam quando cada janela do plano renova, e o daemon já guarda isso para mostrar os limites.

## Decisão

- **Desligado por padrão.** Continuar sozinho gasta o plano sem um pedido na hora, e quem decide isso é o usuário.
- **Só com a hora conhecida.** Se a janela recusada não diz quando renova, ou se a recusa foi por excesso de pedidos, nada é marcado. Com mais de
  uma janela esgotada, vale a última a renovar. A janela de outro modelo não conta: a semanal do Opus não segura uma conversa no Sonnet.
- **Na mesma sessão**, com uma mensagem do daemon que aparece na conversa.
- **O usuário vê a hora e pode cancelar.** O aviso da falha diz "continua sozinha às 14:32", com **Cancelar**. Qualquer mensagem, reenvio,
  conclusão, volta a uma mensagem anterior ou cancelamento desmarca, e desligar a opção desmarca todas, menos as pedidas numa conversa.
- **O usuário pode pedir numa conversa só.** **Continuar quando renovar**, no aviso da falha, vale com a opção desligada e para uma volta. O
  clique já é o pedido que a opção desligada esperava, e por isso ele não conta o teto das três.
- **O segundo plano não adia a volta.** Com um comando ainda rodando, a tarefa só falha quando ele acaba, e até lá o limite pode já ter renovado.
  A volta é marcada quando a resposta falha, e na hora a mensagem vai ao mesmo processo. Trocar de agent
  ([ADR 0049](0049-continuar-com-outro-agent.md)) a desmarca: seriam dois agents na mesma pasta.
- **Até três vezes seguidas** sem uma mensagem do usuário. Depois disso, a conversa espera por ele.
- **Com um atraso de até quatro minutos e meio**, fixo por tarefa, para as conversas da mesma conta não voltarem todas no mesmo segundo.
- **Só a tarefa do usuário.** A falha de uma subtarefa, ou do que um terminal delegou, é de quem delegou, e o passo de workflow tem a tentativa dele.
- **O agendamento mora na tarefa** e sobrevive ao reinício do daemon. Se a hora passou com ele parado, a conversa continua quando ele sobe.

## Alternativas

- **Usar `auto_retry`.** Reenviar começa do zero, e refaz o que já estava feito.
- **Ligado por padrão.** Uma tarefa esquecida consumiria a janela nova antes de o usuário precisar dela.
- **Tentar de tempos em tempos quando a hora não é conhecida.** Cada tentativa abre a CLI para receber a mesma recusa.

## Consequências

- Vale para as CLIs que dizem a hora da renovação. Nas outras, a tarefa falha como antes. O Antigravity a diz por um
  comando que roda depois do turno, e a hora aparece alguns segundos depois da falha.
- Se o limite voltar a encher por outra conversa antes da hora marcada, a volta passa para a renovação seguinte e não conta como tentativa.
- O computador pode [dormir](../../referencia/configuracoes-do-app.md#sono-do-computador) durante a espera. O relógio é conferido ao acordar.
