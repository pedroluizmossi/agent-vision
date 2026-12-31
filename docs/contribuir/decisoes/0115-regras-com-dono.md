# 0115. As regras do usuário têm dono, e o agent só sugere

- **Status:** aceita
- **Data:** 2026-12-31
- **Amplia:** [0108](0108-preferencias-em-toda-tarefa.md)

## Contexto

As preferências do ADR 0108 valiam em tudo. O que era de um projeto virava uma linha nas instruções dele, sem data nem origem, e não havia lugar para o que é só
de um bot ou do Assistente. E o usuário precisava lembrar de guardar: a mesma correção voltava em outras conversas.

## Decisão

1. **Uma lista só, e cada regra com um dono:** tudo, um projeto, o Assistente ou um bot (`RuleOwner`). A regra só chega ao dono, e o limite de 20 vale para cada
   um. A lista gravada antes continua valendo em tudo. Projeto ou bot apagado leva as regras dele.
2. **A regra guarda de onde veio:** quem a escreveu, a frase do usuário e a conversa.
3. **O agent só sugere** (`rule_suggest`, ou o `rule` de uma pergunta). A sugestão espera o clique, e a descartada não volta. A exceção é o pedido por escrito
   ("lembra que…"), num turno do usuário e fora de um bot. O daemon procura a frase no texto que ele digitou. Mensagem do Assistente ou de um bot ([0114](0114-a-mensagem-diz-quem-a-escreveu.md)), opção marcada, painel, tarefa sugerida, item de
   fora, citação, texto do app, mensagem de mais de 600 caracteres e frase que o agent já tinha escrito não contam. Cada frase guarda uma regra só.
4. **As regras vão nas instruções da CLI**, como antes: o agent as tem desde a primeira mensagem, e elas sobrevivem ao resumo da conversa. O pedido e as regras
   do projeto vêm antes.
5. **A conversa nova também começa sabendo** como terminaram as últimas do Assistente, do bot ou do agendamento e o que o usuário já respondeu sobre o mesmo
   pull request ou issue. Sai do banco, pelo número citado, e entra como dado de outros agents, nunca como pedido.
6. **O Assistente guarda a regra de um projeto na lista**, e não mais nas instruções dele. O que já está lá fica.

## Alternativas descartadas

- **Uma lista em cada lugar** (projeto, bot, Assistente): seriam quatro telas e quatro formatos para a mesma coisa, sem uma visão do que está guardado.
- **O agent guardar sozinho:** ele lê textos de outras pessoas, e uma frase plantada ali valeria para as próximas conversas.
- **Uma ferramenta para o agent consultar as regras:** ele teria de lembrar de chamá-la, e a regra faltaria justo quando importa.
- **Tabela nova, busca por semelhança ou resumo por IA:** uma lista curta cabe inteira nas instruções.

## Consequências

- Uma tarefa pode receber as regras de mais de um dono, cada um com até 20.
- A conferência da frase usa uma lista curta de expressões em português e inglês. Um pedido escrito de outro jeito vira sugestão.
- Um texto curto colado sem aspas é igual a um digitado: o daemon não os distingue. Por isso a regra guardada aparece na conversa, com **Desfazer**.
- O pacote de configuração leva só as regras que valem em tudo.
