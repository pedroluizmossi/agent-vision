# 0072. Uma tela só para tarefa, chat e sessão

- **Estado:** aceita (altera a [0031](0031-chat-como-porta-de-entrada.md) nas telas e nas listas, e a
  [0049](0049-continuar-com-outro-agent.md) no caminho da retomada)
- **Data:** 2026-12-26

## Contexto

O chat e a tarefa são o mesmo `Task`, com os mesmos eventos, mas tinham telas separadas. A do chat ficou para trás: arquivos, terminal,
encerrar, reenviar e retomar depois de um reinício só existiam na da tarefa, ou no botão direito. Clicar num arquivo citado tirava
a pessoa do chat. O trabalho que um chat delegava herda a marca dele e sumia da revisão, do Início e do **Aguardando você**. A sessão
local era só leitura: continuar pedia um diálogo e abria a conversa no painel de baixo.

Quem usa o app conversando passava a maior parte do tempo na tela com menos recursos.

## Decisão

1. **Uma tela** (`TaskView`) mostra a tarefa e o chat: mesmo cabeçalho, menu **Mais**, avisos, arquivos e painel. Estar no quadro é só
   um atributo. O que muda no chat é o que não faz sentido numa conversa que continua: não há cartão de resultado nem "Concluída" a
   cada resposta.
2. **O endereço segue a marca** (`conversationRoute`): `#/chat/<id>` para as conversas do usuário, `#/tasks/<id>` para as demais. Um
   link pelo endereço errado é corrigido na abertura, então links antigos continuam valendo.
3. **A versão estreita continua** (`ChatView`) no painel de baixo, na Ajuda e na conversa do projeto, onde não cabem arquivos e editor.
4. **O que espera o usuário aparece, venha de onde vier.** Falhas, entregas retidas e revisões de chats e do que eles delegam entram no
   **Aguardando você** e no Início. O quadro, as contagens e o resumo diário seguem só com tarefas: misturar conversa com trabalho
   planejado tiraria o sentido dos números.
5. **A sessão local tem campo de resposta.** Ela continua só lida: a primeira mensagem a retoma como chat, que abre no lugar dela, com o
   nome da sessão. O histórico de antes é lido da sessão a pedido, no topo do chat, e não é copiado para o banco.
6. **Uma sessão tem um dono.** Se ela já é de uma conversa do app, a tela leva até lá em vez de abrir uma segunda. Aberta em outro lugar,
   ela avisa e não impede: o app não sabe com certeza se um terminal de fora ainda está vivo.

## Alternativas

- **Copiar para o chat os botões que faltavam.** Resolveria hoje, e a diferença voltaria no próximo recurso da tarefa.
- **Pôr os chats no quadro.** Uma conversa não tem começo, fim nem critério de aceite; encheria as colunas.
- **Importar o histórico da sessão ao continuar.** Duplicaria no banco o que a CLI já guarda, e o uso contaria duas vezes.
- **Bloquear a resposta quando a sessão se mexeu há pouco.** O sinal é o arquivo mudar, e ele muda também quando a pessoa acabou de sair
  do terminal, que é quando ela vem responder aqui.

## Consequências

- Recurso novo da conversa entra em `TaskView` e vale para os dois. No `ChatView` só entra o que cabe no painel.
- `POST /api/sessions/{agent}/{id}/continue` aceita `attachments` (só com o token mestre) e grava `handoff.*` também na retomada pela
  mesma CLI. O reenvio dessa conversa começa outra sessão e perde a marca.
- `GET /api/tasks/dashboard` passa a trazer os chats do usuário, com `chat` em cada resumo.
