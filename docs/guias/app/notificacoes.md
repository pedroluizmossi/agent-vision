---
id: notificacoes
title_en: Notifications
category: settings
order: 30
icon: Bell
---

# Notificações

Em **Configurações → Notificações**, escolha os avisos de conclusão e falha, o alerta de custo e o resumo do dia.
Para silenciar os avisos temporariamente, use **Não perturbe**.
Para receber avisos mesmo com o app fechado, configure o [Webhook](../integracoes/webhook.md).
Nos filtros, você também pode incluir perguntas, pedidos de permissão e aprovações pendentes.

## Quando o app avisa

O app avisa quando uma tarefa termina ou falha, e quando ela espera você: uma pergunta, uma permissão ou um
pedido de aprovação, de um bot ou do [Assistente](assistente.md#níveis). É uma notificação do sistema se a janela estiver fora de foco, ou um aviso dentro do app se
você estiver em outra tela. Com a tarefa aberta e a janela em foco, não avisa: o cartão já está na conversa.

Cada pergunta avisa uma vez só: a que o agent deixa enquanto trabalha, quando aparece; a do fim do turno,
quando ele acaba. Se o turno acabar com a mesma pergunta ainda aberta, não há um segundo aviso, a não ser que o primeiro não
tenha aparecido porque você estava na conversa.

Cada pedido de aprovação também avisa uma vez, na hora em que aparece. O do [`@assistente`](assistente.md#de-dentro-de-outra-conversa)
avisa na conversa que o chamou. O fim do turno que fez o pedido não gera outro aviso, a não ser que o primeiro não tenha
aparecido porque você estava na conversa: aí o pedido avisa nessa hora. O fim ou a pergunta que vier depois, com ele ainda aberto, entra
embaixo dele no mesmo aviso.

Uma tarefa de [outra máquina](tarefa.md#tarefa-em-outra-máquina) avisa pelas mesmas opções, com o nome da máquina: quando termina, falha, pergunta,
pede permissão ou é recusada. O que aconteceu com o app fechado não gera aviso ao abri-lo, e uma ligação que cai e volta não repete nenhum.
Num [passo de workflow](workflows.md#rodar-um-passo-em-outra-máquina) só a pergunta e o pedido de permissão avisam: o fim quem conta é a execução.
Quando muitos fins se juntam num aviso só e um deles é de outra máquina, **Ver tarefas** abre [Todas as tarefas](tarefas.md#todas-as-tarefas), onde
as de lá aparecem.

O aviso diz quem fala (o Assistente, o bot, o agent salvo ou o título da conversa), o projeto ou o número da
pergunta, e o que aconteceu: o começo da resposta final, a causa da falha ou a pergunta. O que parece senha ou
token aparece como `•••`.

### No app

- **Clique** no aviso, ou em **Abrir conversa**, para ir à pergunta ou ao fim da conversa. Os avisos de workflow,
  de job e de work item abrem a execução, a [Atividade](atividade.md) e o item.
- **Responder** mostra as opções ali mesmo, com a recomendada marcada, como em
  [Aguardando você](README.md#aguardando-você). Sem opções, abre a conversa com o cursor no campo. Se a
  resposta não chegar ao daemon, o aviso fica e diz o erro.
- O aviso que espera uma resposta fica até você responder ou fechar, e sai sozinho se ela for respondida em
  outro lugar, retirada ou se a conversa for cancelada. Os outros somem em 5 segundos.
- Uma conversa tem um aviso por vez: o seguinte atualiza o que está na tela. O de custo e o de permissão aparecem à parte, sem
  tirar o que já estava ali. Quando vários trabalhos terminam
  quase juntos, dois aparecem e o resto vira um resumo.
- **F6** leva o foco aos avisos e de volta; **Esc** fecha o que está com o foco, sem abrir a conversa.

### No sistema

Clicar na notificação do sistema traz a janela para a frente, mesmo minimizada ou na bandeja, e abre a mesma tela
que o aviso do app. As respostas ficam no app.

| Onde | Clique | Some quando a pergunta é respondida |
| --- | --- | --- |
| Linux | sim, se o servidor de notificações informar o clique | sim |
| Windows | só enquanto o aviso está na tela, não na Central de Ações | não |
| Navegador | sim | sim |

Com o app aberto em duas janelas do mesmo navegador, só uma mostra a notificação do sistema.

### O que avisar

Em **Configurações → Notificações**:

| Opção | Padrão |
| --- | --- |
| **Avisar quando uma tarefa termina**: liga ou desliga tudo | ligado |
| **Avisar quando uma tarefa**: **Termina**, **Falha**, **É cancelada**, **Fica pronta para revisar** (worktree aguardando merge), **Espera a sua resposta** ([pergunta do agent](tarefa.md#perguntas-do-agent), no meio ou no fim do turno, ou pedido de aprovação de um [bot](bots.md#pedidos-de-aprovação) ou do [Assistente](assistente.md#níveis)) | todas menos **É cancelada** |
| **Avisar também de subtarefas delegadas por outros agents** | desligado |
| **Avisar quando um job em segundo plano terminar**: benchmarks e as outras operações da [Atividade](atividade.md), quando terminam ou falham (não quando você cancela) | ligado |
| **Onde avisar**: **Sistema + app**, **Só no app** ou **Só do sistema** | **Sistema + app** |
| **Tocar um som curto** (um bipe) | desligado |

O botão **Testar notificação** mostra um aviso de exemplo com as escolhas atuais, mesmo com os avisos desligados ou no
**Não perturbe**.

A linha **Permissão do sistema** mostra se a notificação do sistema pode aparecer: **Concedida**, **Negada**,
**Ainda não pedida** ou **Não suportada aqui**. Enquanto ninguém respondeu, **Pedir permissão** faz o pedido
(só por clique: o navegador ignora pedidos fora de um gesto). Negada, libere nas configurações do navegador ou
do sistema, ou escolha **Só no app**. O primeiro passo do [assistente de configuração](README.md#primeiros-passos)
traz as mesmas linhas.

A causa que a falha traz é a da [Tela da tarefa](tarefa.md#falhas). No app desktop,
a notificação do sistema passa pelo `tauri-plugin-notification`, que ocupa o lugar do `Notification` do
navegador: a permissão e o pedido são os do sistema operacional.

## Alerta de custo

Em **Avisar quando uma tarefa passar de (US$)**, o app avisa uma vez quando o
custo dela passa do valor escolhido. As CLIs informam o custo no fim de cada turno, então ele costuma chegar junto do aviso de fim. Vazio desliga (o padrão).

## Resumo do dia

Em **Configurações → Notificações → Resumo do dia como notificação**, escolha um horário (9h, 12h, 17h,
18h ou 20h; desligado por padrão). Uma vez por dia, com o app aberto, chega um aviso com as tarefas e os
chats de hoje, quantas concluíram, quantas falharam e o custo. Com os avisos desligados, a opção fica desabilitada.

## Não perturbe

O **Não perturbe** fica em Configurações → Notificações e na paleta. Ligado, o horário em que acaba aparece no
cabeçalho, e um clique nele muda ou desliga. Ele cala todos os avisos por 1 hora ou até
amanhã às 8h, sem mudar as configurações. A pergunta ou o pedido que chegou nesse tempo continua em **Aguardando você**. Fica só neste app, em `av.dnd`.
