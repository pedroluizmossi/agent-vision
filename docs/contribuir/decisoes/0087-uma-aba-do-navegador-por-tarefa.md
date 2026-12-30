# 0087. Cada tarefa trabalha na própria aba do navegador

- **Estado:** aceita e implementada (completa a [0083](0083-navegador-na-janela-do-app.md) e muda o item 3 da [0085](0085-interface-do-plugin-fica-no-painel.md))
- **Data:** 2026-12-30

## Contexto

A 0083 deixou uma aba ativa só, para o usuário e para todas as tarefas. Duas tarefas navegando trocavam a página uma da outra, e um agent
tirava da tela o que o usuário estava lendo.

## Decisão

1. **A tarefa é a do contexto da chamada** (`context.task_id`), que o daemon já manda. O agent não escolhe nem informa a tarefa.
2. **`navigate` abre a aba da tarefa atrás da que o usuário vê.** Sem aba própria, as outras ferramentas usam a do usuário: é o caso de
   "olhe esta página". Se ela for de outra tarefa, só dá para ler.
3. **A aba que fechou é avisada uma vez.** Passar em silêncio para a do usuário faria o agent clicar na página errada.
4. **No app desktop, quem guarda de quem é cada aba é o app.** O plugin para quando ninguém o usa, e as abas continuam. No Chrome sem
   janela, os dois acabam juntos, e o plugin guarda.
5. **Os logins são os mesmos em todas as abas.** Um perfil por tarefa pediria login de novo a cada uma.
6. **O painel diz qual aba mostra**, e segue a do agent só na conversa aberta. É uma preferência.
7. **As abas dos agents têm teto (12)**, e a mais antiga dá lugar à nova.
8. **O console e a rede são ouvidos numa conexão à parte**, e o app repassa a cada conexão só os avisos que ela ligou. Na dos comandos, que
   ninguém lê entre um e outro, eles encheriam a fila. Os avisos com cookies não passam.

## Consequências

- Até 8 abas ficam conectadas ao plugin. No app, cada uma continua desenhada fora da tela, com o gasto de uma página aberta.
- O navegador ainda executa um comando por vez: uma página lenta de uma tarefa atrasa as outras.
- **Recusado:** pedir a aba em toda chamada. O agent esqueceria, e os prompts que já existem deixariam de funcionar.
