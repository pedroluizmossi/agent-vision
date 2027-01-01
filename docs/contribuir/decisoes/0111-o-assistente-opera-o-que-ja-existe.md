# 0111. O assistente opera serviços, workflows, agendamentos e perguntas

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

O [assistente](0039-assistente-que-controla-o-agent-vision.md) via serviços, agendamentos e bots, mas só explicava onde mexer neles. Uma conversa de projeto já
subia serviços, o app já rodava workflows e respondia aos agents, e cada um fazia isso por uma função do `Manager` ou do daemon.

## Decisão

1. **As ferramentas novas só conferem e chamam** a função que já atende o app, a CLI e os bots
   ([ADR 0110](0110-problemas-e-consertos-no-core.md)). Os serviços rodam no daemon, então o core pede por uma porta (`ServiceRunner`).
2. **O risco decide o clique.** Subir ou parar um serviço, rodar um workflow e pedir a um bot seguem o nível. Criar, mudar, ligar, desligar ou apagar um
   agendamento sempre pede o clique, porque ele roda depois sem ninguém olhando.
3. **Quem responde a um agent continua sendo o usuário** ([ADR 0053](0053-perguntas-ao-usuario.md)). O assistente leva a resposta com as palavras dele, e
   o clique é que a entrega.
4. **O que ele abre é dele.** A execução de workflow guarda a conversa que a pediu, e a execução de um bot nasce como subtarefa dela. Parar ou retomar o que
   outra pessoa ou automação abriu pede o clique.
5. **O serviço que ele sobe é do usuário**, e continua de pé quando a conversa acaba.
6. **O cartão mostra o pedido inteiro** e, num agendamento, a primeira data. O de um workflow diz o acesso e todas as entradas. Antes, só o começo do
   texto aparecia.
7. **O clique vale para o que o cartão mostrou.** O pedido guarda como estava o agendamento ou a preferência que ele muda, e o acesso do workflow ou do bot.
   Se isso mudou enquanto ele esperava, aprovar é recusado, em vez de desfazer o que o usuário fez ou rodar com mais acesso.
8. **O `@assistente` não sobe o acesso de quem o chamou.** De uma conversa só leitura, mexer num serviço e rodar um workflow que escreve pedem o clique, e o
   bot só lê.
9. **O terminal ganha o mesmo:** `av workflow` e `av answer`.

## Alternativas descartadas

- **Dar ao assistente as ferramentas de serviço das conversas de projeto:** elas não passam pelo nível nem pelo registro de mudanças.
- **Agendar sem clique no nível total:** o erro só apareceria dias depois, e rodando sozinho.
- **Deixar o assistente responder pelas regras que já conhece:** uma resposta errada em nome do usuário custa mais que um clique.
- **Aplicar o pedido antigo sobre o agendamento de agora:** o cartão já não descreveria o que o clique grava.

## Consequências

- A conversa do assistente recebe mais nove ferramentas, que ocupam contexto em todo turno.
- Serviço com credencial do cofre continua sendo iniciado só pelo usuário, na janela Serviços.
- A execução que ele abre fica como pedida pelo usuário, com o id da conversa em `origin_id`. Uma origem própria impediria a versão anterior de ler a lista de
  execuções.
