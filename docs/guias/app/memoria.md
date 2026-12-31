---
id: memoria
title_en: Memory
category: work
order: 45
icon: Brain
keywords: ["memória", "preferências", "regras", "lembrar", "sempre", "instruções gerais", "memory", "preferences", "rules", "remember", "custom instructions"]
---

# Memória

As regras que os agents já sabem ao começar uma conversa, com qualquer CLI: "PR sempre com imagens de antes e
depois", "Responda em português", "Neste projeto, rode o lint antes do commit". Elas ficam em
**Configurações → Memória**.

## O que se guarda

Frases curtas sobre como você quer o trabalho, com até 300 caracteres e até 20 por dono. Cada uma mostra a data,
a frase em que você disse aquilo (ou quem a propôs) e, se nasceu numa conversa que ainda existe, **Ver a conversa**.
Estado que muda, como um pull request aberto ou o CI verde, não se guarda: o agent consulta. Não escreva senhas nem
tokens: o texto vai para o agent, e o daemon recusa o que parece segredo.

## Quem guarda

Só entra o que você mandou guardar:

- **Escrever uma regra**, na própria tela.
- **Lembrar disto**, ao passar o mouse numa mensagem sua: o texto abre para você ajustar e escolher onde vale.
- **Valer sempre**, numa pergunta de um agent que propõe uma regra.
- **Pedir por escrito** numa conversa: "lembra que…", "anota…", "daqui pra frente…". O agent guarda na hora, e a linha da conversa traz
  **Editar** e **Desfazer**. Num texto citado, numa mensagem de mais de 600 caracteres ou num bot, vira sugestão. O
  [Assistente](assistente.md#preferências) sempre espera o seu clique.
- **Aceitar a sugestão de um agent**: ela aparece na conversa e nesta tela, com **Guardar** e **Não**. A recusada não volta.

Em **Em tudo**, **Procurar o que eu repito** abre uma conversa com o Assistente, que lê as suas respostas
recentes e propõe o que se repete, com a prova de cada uma.

## A quem chega

Cada regra tem um dono e só chega a ele:

| Dono | A quem chega |
| --- | --- |
| **Em tudo** | toda conversa nova |
| um projeto | as conversas daquele projeto |
| **Assistente** | as conversas do Assistente |
| um bot | as conversas daquele bot |

Os botões no alto da tela trocam de dono e mostram quantas regras cada um tem. **Em tudo** e **Assistente**
aparecem sempre; os projetos e os bots, quando têm regra ou sugestão, além do projeto em que você está. O pedido e as [instruções do projeto](projeto.md#instruções-do-projeto)
valem mais que a regra, se disserem outra coisa. **Mudar uma regra vale para as conversas novas**; as que já
existem ficam como estão.

## Como apagar

A lixeira **esquece** a regra, e o aviso oferece **Desfazer**. Ela não vai para mais nenhuma conversa nova.
O lápis edita o texto.

## Na conversa

- **Começar sabendo**: uma conversa nova recebe as regras do dono, como terminaram as últimas conversas e o que
  você já decidiu no mesmo pull request ou issue. Quem recebe as últimas conversas é o Assistente, um bot (as dele) e um
  agendamento (a última execução). A linha **Lembrou de…** mostra o que chegou. Desligada, vão só as regras, sem a linha.
- **Sugestões dos agents**: os agents podem propor uma regra, numa linha da conversa, sem parar o trabalho.
  Desligada, eles não sugerem.

As duas vêm ligadas.

## E o ai-memory

A memória daqui é do agent-vision e não depende de nada instalado. O [ai-memory](../integracoes/ai-memory.md) é
opcional e continua à parte: guarda o histórico das sessões e a busca nele. As regras desta tela não vão para ele,
e o que ele guarda não aparece aqui.

As decisões estão nos ADRs [0108](../../contribuir/decisoes/0108-preferencias-em-toda-tarefa.md) e [0115](../../contribuir/decisoes/0115-regras-com-dono.md).
