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

- quem criou aquele agent, se alguém criou;
- os **Agents** da árvore: os subagentes, os teammates (agent teams do Claude Code) e as subtarefas, com quantas mensagens
  cada um trocou e o estado. Eles [filtram as mensagens](#filtrar-por-agent). Na tarefa, o nome de um [subagente da CLI](tarefa.md#subagentes-da-cli) abre a conversa dele; as
  mensagens entre os dois não aparecem no fio;
- em **Criou**, só os filhos que ainda não estão na árvore, como um subagente que o app não indexou;
- o que uma conversa do Claude Code mandou a outra conversa ou sessão com a ferramenta `SendMessage`, nas duas pontas, com o estado
  (enviada, entregue ou lida). A mensagem aparece alguns segundos depois do envio, quando o app relê o histórico da CLI;
- as mensagens, em uma de três formas: **Lista**, **Fluxo** ou **Raias**.

Numa tarefa, o que você escreveu e o que o agent respondeu a você também contam, inclusive quando você fala direto com
uma subtarefa. Você aparece como **você**. O que o [Assistente](assistente.md) ou um [bot](bots.md) escreveu a uma tarefa aparece com o
nome dele e, se você clicou para enviar, com **aprovado por você**. O que um agendamento ou a API mandou aparece como **você**, e
também as mensagens do Assistente e dos bots de antes da versão que passou a guardar o autor.

Uma tarefa com subtarefas abre no **Fluxo**, e o resto, na **Lista**. O app lembra a última forma escolhida.
No Fluxo, quem criou o agent e a lista de agents somem, porque os cartões já mostram os dois.
**Ampliar** abre o Fluxo ou as Raias em tela grande.

### Filtrar por agent

Na Lista e nas Raias, marque agents para escolher as mensagens:

- nenhum marcado: todas, inclusive as trocadas entre outros agents (**Entre outros**, na Lista);
- um marcado: tudo o que ele mandou e recebeu;
- dois ou mais: só o que eles trocaram entre si. Marque dois teammates, por exemplo, para ler a conversa deles.

Uma subtarefa ou um subagente abre com ele mesmo marcado. **Mostrar todos** desmarca. O ícone no fim da linha abre a tarefa
ou a sessão do agent. A escolha vale enquanto a tela está aberta.

### Fluxo

Use para ver quem fez o quê. Cada agent é um cartão, ligado a quem o chamou, com:

- o papel, a CLI, o número de mensagens e o estado;
- o último pedido que recebeu;
- o que respondeu a ele. Enquanto o agent trabalha, o que ele faz agora e há quanto tempo; na fila, por que espera;
- o tempo, o custo e, em quem delegou, o custo da **equipe**: o dele somado ao de todos embaixo;
- as linhas que mudou na worktree e se o trabalho foi **mesclado** ou **descartado**;
- o resultado da última revisão (**aprovado**, **pede mudanças** ou o número de achados), com uma linha pontilhada de quem
  revisou até o trabalho revisado;
- quantos **pedidos** recebeu de quem o chamou, quando foi mais de um.

O agent parado à espera de você fica destacado, com **Responder**: a pergunta abre ao lado e você responde ali.

A linha cheia liga quem delegou a quem recebeu; fica azul enquanto a subtarefa roda e vermelha se falhou. A tracejada é uma conversa fora da
hierarquia, com o número de mensagens: entre duas subtarefas, sua com uma delas, ou do Assistente com uma tarefa que ele não delegou. A seta aponta para quem recebeu. Clique num cartão para ler as mensagens
dele, ou na linha tracejada para ler só as dos dois. O ícone no canto do cartão abre a tarefa ou a sessão.

No painel estreito os cartões formam uma árvore com recuo. Em tela larga viram um organograma, com zoom, e mais de cinco
filhos do mesmo agent ocupam duas fileiras.

### Raias

Use para ver a ordem. Cada agent é uma coluna e cada mensagem, uma seta, de cima para baixo no tempo. O diagrama abre nas
mais novas.

- Clique numa seta para ler a mensagem inteira. A tracejada ainda não foi lida, e a vermelha falhou.
- Pausas de um minuto ou mais aparecem entre as setas.
- Um agent que também delegou forma uma equipe com os dele. Clique em **equipe de** para recolhê-la.

### Lista

O fio das mensagens como um chat em grupo, em ordem de horário.

- Cada participante tem avatar e cor própria (por enquanto, um tom fixo tirado do nome).
- As mensagens do agent aberto ficam à direita e as dos outros à esquerda; mensagens seguidas do mesmo
  remetente ficam juntas.
- O texto aparece formatado; uma mensagem longa começa recolhida, com **Mostrar mais**.
- Cada mensagem diz de quem para quem, com link quando o outro lado é uma sessão ou tarefa conhecida.
- Ícones de enviada, entregue e lida, com o horário de cada etapa ao passar o mouse.
- **Inferida** marca uma ligação feita por texto e horário parecidos, sem a chave da CLI. **Configurações
  → Comunicação → Mostrar mensagens inferidas** esconde essas mensagens.
- **Relatório final** é a resposta de um subagente a quem o criou.
- **Conteúdo cifrado pelo Codex** não é erro: o Codex grava cifrado o que o pai manda ao filho, então o
  texto não pode ser lido.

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
