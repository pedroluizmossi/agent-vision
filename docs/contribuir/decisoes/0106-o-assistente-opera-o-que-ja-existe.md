# 0106. O assistente opera serviços, workflows, agendamentos e perguntas

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

O [assistente](0039-assistente-que-controla-o-agent-vision.md) via serviços, agendamentos e bots, mas só explicava onde mexer neles. Uma conversa de projeto já
subia serviços, o app já rodava workflows e respondia aos agents, e cada um fazia isso por uma função do `Manager` ou do daemon.

## Decisão

1. **As ferramentas novas só conferem e chamam** a função que já atende o app, a CLI e os bots
   ([ADR 0105](0105-problemas-e-consertos-no-core.md)). Os serviços rodam no daemon, então o core pede por uma porta (`ServiceRunner`).
2. **O risco decide o clique.** Subir ou parar um serviço, rodar um workflow e pedir a um bot seguem o nível. Criar, mudar, ligar, desligar ou apagar um
   agendamento sempre pede o clique, porque ele roda depois sem ninguém olhando.
3. **Quem responde a um agent continua sendo o usuário** ([ADR 0053](0053-perguntas-ao-usuario.md)). O assistente leva a resposta com as palavras dele, e
   o clique é que a entrega.
4. **O que ele abre é dele.** A execução de workflow guarda a conversa que a pediu, e a execução de um bot nasce como subtarefa dela. Parar ou retomar o que
   outra pessoa ou automação abriu pede o clique.
5. **O serviço que ele sobe é do usuário**, e continua de pé quando a conversa acaba.
6. **O cartão mostra o pedido inteiro** e, num agendamento, a primeira data. Antes, só o começo do texto aparecia.
7. **O terminal ganha o mesmo:** `av workflow` e `av answer`.

## Alternativas descartadas

- **Dar ao assistente as ferramentas de serviço das conversas de projeto:** elas não passam pelo nível nem pelo registro de mudanças.
- **Agendar sem clique no nível total:** o erro só apareceria dias depois, e rodando sozinho.
- **Deixar o assistente responder pelas regras que já conhece:** uma resposta errada em nome do usuário custa mais que um clique.

## Consequências

- A conversa do assistente recebe mais nove ferramentas, que ocupam contexto em todo turno.
- Serviço com credencial do cofre continua sendo iniciado só pelo usuário, na janela Serviços.
- Execuções abertas pelo assistente têm a origem `assistant`, que uma versão anterior do app não conhece.
