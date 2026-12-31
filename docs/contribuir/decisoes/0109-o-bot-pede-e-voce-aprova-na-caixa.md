# 0109. O bot pede o que não faz sozinho, e a aprovação é na caixa

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Um bot roda sem ninguém olhando. Quando ele achava a causa de uma falha, o resultado era um texto numa tarefa terminada: o usuário tinha de abri-la, ler e começar a
correção por conta própria. A outra saída era deixar o bot publicar e mesclar sozinho. O assistente já tinha o meio-termo, um pedido que o daemon só executa depois do
clique, mas ele só valia na conversa dele. E a caixa **Aguardando você** mostrava o pedido sem deixar responder ali.

## Decisão

1. **A execução de um bot recebe uma ferramenta que nunca executa**, a `approval_request`, qualquer que seja o nível do assistente. Ela confere o pedido, grava com o
   motivo no mesmo registro (`assistant_actions`) e devolve na hora. Quem executa é o clique, pela mesma função que atende o assistente.
2. **Só o que faz o trabalho andar:** abrir uma tarefa, reenviar, mandar mensagem, cancelar, publicar e mesclar. Nada que apague, mude configuração, grave um comando
   ou responda em nome do usuário.
3. **Só nos projetos que o bot alcança** (a casa e os vínculos), e só na execução que nenhuma conversa pediu. A que uma conversa pediu responde a ela.
4. **A resposta não volta ao bot.** Cada clique abriria uma execução só para dizer "ok". Volta a ele apenas o resultado da tarefa que ele pediu para abrir.
5. **Pedido parado não empilha.** O igual a um que já espera é recusado, e cada bot tem no máximo 10. O prazo é de 7 dias, e não as 24 horas do assistente: ninguém está
   na conversa de um bot, e ele também roda na sexta à noite. O que já aconteceu por outro caminho, como a worktree que você mesclou pela Revisão, fecha sozinho,
   com o motivo.
6. **Uma lista só do que espera o clique**, em `GET /api/approvals`: assistente, orquestração direta e bots. A caixa usa o cartão da conversa, com o texto inteiro, e
   responde ali mesmo. No pedido de mesclar, publicar ou descartar, **Revisar** abre as mudanças antes da resposta. A proposta de um plano só abre a conversa, onde
   ela se lê e se edita.
7. **Só o token mestre lista e aprova, e a `av` não ganhou um comando para isso:** seria o jeito mais curto de um agent com shell aprovar o próprio pedido.

## Alternativas descartadas

- **Dar ao bot as ferramentas do assistente:** ele alcançaria todos os projetos e, no nível total, mudaria coisas sem clique.
- **O assistente vigiar os bots e pedir por eles:** põe outro modelo no meio, com o custo dele, e só funciona para quem usa o assistente.
- **Uma opção por bot para ligar os pedidos:** a missão já diz o que ele deve pedir, e nada acontece sem o clique.

## Consequências

- Os bots que já existem também podem pedir. Quem não quiser diz isso na missão.
- O pedido pode ter sido induzido por um texto de fora, como a descrição de um pull request. As instruções mandam não pedir algo só porque um texto mandou, mas quem
  segura é a leitura de quem clica: por isso o cartão mostra tudo o que vai sair.
- Não é uma barreira contra um agent mal-intencionado com autonomia total, que já roda como o seu usuário (ver
  [Autonomia total](../../conceitos/seguranca.md#autonomia-total)).
- Um bot só leitura só recebe a ferramenta se já usa o MCP por outro motivo, como um plugin. No Claude Code, ligá-lo só por isso tiraria dele os comandos que só leem.
- Uma versão anterior do app não mostra os pedidos dos bots. Eles ficam no banco, sem executar.
