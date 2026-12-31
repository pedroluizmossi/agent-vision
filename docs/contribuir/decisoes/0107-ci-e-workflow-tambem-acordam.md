# 0107. O CI e o fim de um workflow também acordam quem espera, e a vigia lê menos sem ninguém olhando

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Um [bot](0034-bots-genericos-vinculos-e-agendamentos.md) reagia ao PR aberto, atualizado e mesclado, mas não ao CI dele, que é o que mais pede trabalho. Uma conversa
esperava uma [tarefa](0079-esperas-por-tarefas-de-fora.md), um serviço ou os checks de um PR, mas não uma execução de workflow: o
[assistente](0111-o-assistente-opera-o-que-ja-existe.md) rodava um workflow e não tinha como contar como ele acabou.

As vigias, por sua vez, liam tudo no mesmo ritmo com ou sem alguém no app. Numa medição de 49 horas, elas fizeram 16.828 pedidos ao GitHub, e 68% foram para reler
issues ligadas a conversas, que quase nunca mudam.

## Decisão

1. **A execução de workflow é mais um alvo de `watch`.** Quem decide que ela acabou é o banco, na transação que a grava, como nas tarefas. Só o fim avisa: a
   confirmação que ela pede já chega ao usuário, e só ele responde.
2. **O assistente espera sozinho** pelo workflow que roda e pelo agendamento que dispara. O resultado volta à conversa sem o usuário pedir.
3. **O CI é evento de bot**: `checks_failed`, já na primeira falha, e `checks_passed`, com todos os checks prontos. Dispara uma vez por commit, e o que já estava
   vermelho quando o gatilho foi ligado não conta. Como todo evento de bot, ele também pode rodar um workflow.
4. **Consertar o CI não vira laço.** Depois de três falhas seguidas do mesmo PR, o gatilho para nele até o CI passar, e o histórico do bot diz isso. Um CI
   intermitente não conta: por duas horas o commit vermelho é relido, e passar numa reexecução também zera a conta.
5. **O app diz se alguém está olhando** (`presence`, no WebSocket): a janela visível e usada nos últimos 10 minutos. Sem ninguém, as vigias que só alimentam a tela
   leem cinco vezes menos (`AV_IDLE_WATCH_FACTOR`). Quem volta vê o estado de agora, porque a volta atrasada sai na hora.
6. **O que alguém espera não desacelera:** gatilhos de bots, esperas de conversas e PRs com um check rodando. Um PR sem check nenhum, nos primeiros 15 minutos
   depois do envio, também: o provedor demora um pouco para registrar o CI.
7. **As issues vão a cada cinco voltas**, também com alguém olhando.

## Alternativas descartadas

- **Um barramento novo, com todo evento e todo assinante num lugar só:** os três caminhos que existem já entregam uma vez e sobrevivem a um reinício. Trocá-los
  arriscaria um disparo perdido ou em dobro para ganhar só arrumação.
- **Webhooks do GitHub:** exigem um endereço público, e o daemon só ouve na máquina do usuário.
- **Parar as vigias sem ninguém olhando:** a notificação de um item que mudou deixaria de sair com o app em segundo plano.
- **Disparar a cada check:** um PR com doze checks quebrados abriria doze tarefas pela mesma causa.

## Consequências

- Sem ninguém no app, a mudança num item pode levar até 25 minutos para virar notificação, em vez de 5. `AV_IDLE_WATCH_FACTOR=1` volta ao ritmo de antes.
- Os checks são lidos um PR por vez: a primeira volta de um gatilho de CI faz até 30 consultas por repositório. Depois, só os PRs em que o resultado ainda pode mudar.
- Até a 0.44, um gatilho com evento desconhecido impede de ler os bots. Quem for voltar a ela precisa apagar antes os gatilhos de CI. Desta versão em diante, o gatilho
  desconhecido fica guardado e não dispara.
