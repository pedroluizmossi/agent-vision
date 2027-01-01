# 0114. A mensagem diz quem a escreveu

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

O assistente e os bots mandam mensagens a tarefas que não delegaram, com o clique do usuário. Elas abriam o turno com a origem do usuário, que é o certo para a
entrega: a resposta não volta ao assistente, e quem lê a conversa é o usuário. Só que o log não guardava mais nada, e a tela punha na boca do usuário um texto que ele só
aprovou. O agent também o lia como dele.

O campo `from` da mensagem não servia: ele é a tarefa que delegou, e é por ele que o resultado volta.

## Decisão

1. **O evento `user_message` ganha `author`**, com o tipo (`assistant` ou `bot`), a conversa ou execução de origem, o nome na hora do envio e se o usuário aprovou.
   Sem o campo, a mensagem é do usuário, de um agendamento ou da API, como antes. O item da fila leva o mesmo campo, e por isso o autor sobrevive à espera, à
   entrada no meio do turno e ao reinício do daemon.
2. **`author` só diz quem escreveu.** A origem do turno continua a do usuário: aprovação, alcance, entrega de resultado, limites e quem responde às perguntas não mudam.
3. **O daemon é quem preenche.** Nenhuma rota aceita um autor. Para repetir uma mensagem depois de uma falha, o cliente manda o número dela (`resend`), e o daemon copia o autor do
   log se o texto for o mesmo.
4. **A CLI recebe uma linha antes do texto**, no formato dos outros avisos do daemon: quem mandou, que o usuário aprovou o envio e que o texto não é dele. O log guarda o
   texto sem essa linha. A subtarefa de quem escreveu não a recebe: ali a mensagem já é do pai.
5. **A resposta lida por uma ferramenta também tem autor.** Ela não abre turno nem passa pelo texto acima: `question_status` e `question_wait` a devolvem com
   `answered_by`, e o daemon grava a mensagem na conversa, no meio do turno.
6. **A mensagem entre duas árvores aparece nas duas**, com o mesmo id. Nos desenhos ela é uma conversa de lado, e não uma delegação.
7. **O que já foi gravado fica como está.** Não há como saber quem escreveu.

## Alternativas descartadas

- **Pôr a conversa do assistente em `from`:** o resultado passaria a voltar para ela, e o turno contaria como invocado.
- **Descobrir o autor pelo registro de pedidos (`assistant_actions`):** só o texto liga os dois, e o registro some com a conversa.
- **Uma origem de turno nova:** cada regra que hoje pergunta se foi o usuário teria de tratar o terceiro caso, para no fim fazer o mesmo.

## Consequências

- Uma versão anterior ignora o campo e mostra a mensagem como do usuário. Se ela regravar uma tarefa com itens na fila, eles perdem o autor.
- O banco ganha um índice só das mensagens com autor. Ele nasce na primeira subida, que lê o log uma vez.
- O que um agendamento ou um cliente da API manda continua contando como do usuário.
