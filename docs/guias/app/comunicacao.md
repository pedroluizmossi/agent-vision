---
id: comunicacao
title_en: Agent communication
category: monitoring
order: 30
icon: Network
---

# Comunicação entre agents

Como o app mostra quem criou quem e quem falou com quem entre agents: a aba **Comunicação**, na tarefa e
na sessão local, e as mensagens de outros agents dentro da aba **Conversa** de uma sessão. A delegação
feita pelo próprio av está em [Orquestração](../orquestracao.md).

## Aba Comunicação

A aba **Comunicação** fica na [sessão local](sessoes.md), ao lado de **Conversa**, e na
[tarefa](tarefa.md). Ela mostra:

- quem criou aquele agent;
- os subagentes, teammates (agent teams do Claude Code) e subtarefas que ele criou, com o tipo, o
  rótulo e o tipo de agent. Na tarefa, o nome de um [subagente da CLI](tarefa.md#subagentes-da-cli) abre a conversa dele; as
  mensagens entre os dois não aparecem no fio;
- a árvore inteira, com o agent de cada nó e quantas mensagens ele trocou;
- o fio de mensagens como um chat em grupo, em ordem de horário.

### O fio de mensagens

- Cada participante tem avatar e cor própria (por enquanto, um tom fixo tirado do nome).
- As mensagens do agent aberto ficam à direita e as dos outros à esquerda; mensagens seguidas do mesmo
  remetente ficam juntas.
- Cada mensagem diz de quem para quem, com link quando o outro lado é uma sessão ou tarefa conhecida.
- Ícones de enviada, entregue e lida, com o horário de cada etapa ao passar o mouse.
- **Inferida** marca uma ligação feita por texto e horário parecidos, sem a chave da CLI. **Configurações
  → Comunicação → Mostrar mensagens inferidas** esconde essas mensagens.
- **Relatório final** é a resposta de um subagente a quem o criou.
- **Conteúdo cifrado pelo Codex** não é erro: o Codex grava cifrado o que o pai manda ao filho, então o
  texto não pode ser lido.

Acima das mensagens, **Só deste agent | Árvore inteira** escolhe entre as mensagens do agent aberto e as
de toda a árvore, inclusive as trocadas entre outros agents (marcadas **Entre outros**), como a
conversa entre dois teammates vista da sessão do líder. A escolha fica lembrada.

As mensagens que falharam ou não chegaram também aparecem no bloco **Mensagens pendentes entre agents**
da [visão geral](visao-geral.md#mensagens-pendentes-entre-agents).

## Mensagens de agents na Conversa

Na aba **Conversa** de uma sessão, o que outros agents mandaram aparece como mensagem do agent, com o
avatar e a cor dele, e não como texto do usuário com as tags da CLI:

| CLI | O que é reconhecido |
| --- | --- |
| Claude Code | agent teams, `SendMessage` entre sessões e a mensagem do agent pai |
| Codex | `agent_message` (o relatório final do subagente, e o pedido do pai, que o Codex grava cifrado) |
| Oh My Pi | o IRC e os relatórios dos subagentes e workers |

- O aviso de que um teammate ficou ocioso vira uma linha discreta com o resumo.
- Os envios (`SendMessage`, `send_message`, `vibe_send`, `write` em `agent://`) aparecem como "Para
  epsilon" com o texto.
- A criação de agents (`Agent`, `spawn_agent`, `task`, `vibe_spawn`) aparece como "Criou o teammate
  delta" ou "Abriu o worker", com o pedido e o resultado ao abrir.
- Os nomes levam à sessão do agent quando ela é conhecida, e as sessões filhas, que a lista de sessões
  não mostra, abrem pelo índice do daemon.
