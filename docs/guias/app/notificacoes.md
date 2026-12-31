---
id: notificacoes
title_en: Notifications
category: start
order: 60
icon: Bell
---

# Notificações

Os avisos que o app dá sobre as tarefas: fim ou falha, custo passando de um valor, resumo do dia, e o
**Não perturbe** para calar tudo por um tempo. As escolhas ficam em **Configurações → Notificações**.
O webhook, que avisa mesmo com o app fechado, está em [Webhook](../integracoes/webhook.md).

## Fim de tarefa

O app avisa quando uma tarefa termina ou falha, e quando ela para esperando você aprovar uma ferramenta:
notificação do sistema se a janela estiver fora de foco, ou um aviso dentro do app se você estiver em outra
tela. Com a tarefa aberta e a janela em foco, não avisa: o cartão já está na conversa. Em
**Configurações → Notificações**:

| Opção | Padrão |
| --- | --- |
| **Avisar quando uma tarefa termina**: liga ou desliga tudo | ligado |
| **Avisar quando uma tarefa**: **Termina**, **Falha**, **É cancelada**, **Fica pronta para revisar** (worktree aguardando merge), **Espera a sua resposta** ([pergunta do agent](tarefa.md#perguntas-do-agent), no meio ou no fim do turno, ou [pedido de um bot](bots.md#pedidos-de-aprovação)) | todas menos **É cancelada** |
| **Avisar também de subtarefas delegadas por outros agents** | desligado |
| **Avisar quando um job em segundo plano terminar**: benchmarks e as outras operações da [Atividade](atividade.md), quando terminam ou falham (não quando você cancela) | ligado |
| **Onde avisar**: **Sistema + app**, **Só no app** ou **Só do sistema** | **Sistema + app** |
| **Tocar um som curto** (um bipe) | desligado |

O botão **Testar notificação** mostra um aviso de exemplo com as escolhas atuais.

A linha **Permissão do sistema** mostra se a notificação do sistema pode aparecer: **Concedida**, **Negada**,
**Ainda não pedida** ou **Não suportada aqui**. Enquanto ninguém respondeu, **Pedir permissão** faz o pedido
(só por clique: o navegador ignora pedidos fora de um gesto). Negada, libere nas configurações do navegador ou
do sistema, ou escolha **Só no app**. O primeiro passo do [assistente de configuração](README.md#primeiros-passos)
traz as mesmas linhas.

A notificação de falha traz a causa provável (ver [Tela da tarefa](tarefa.md#falhas)). No app desktop,
a notificação do sistema passa pelo `tauri-plugin-notification`, que ocupa o lugar do `Notification` do
navegador: a permissão e o pedido são os do sistema operacional.

## Alerta de custo

Em **Avisar quando uma tarefa passar de (US$)**, o app avisa uma vez, enquanto a tarefa roda, quando o
custo dela passa do valor escolhido. Vazio desliga (o padrão).

## Resumo do dia

Em **Configurações → Notificações → Resumo do dia como notificação**, escolha um horário (9h, 12h, 17h,
18h ou 20h; desligado por padrão). Uma vez por dia, com o app aberto, chega um aviso com as tarefas e os
chats de hoje, quantas concluíram, quantas falharam e o custo. Com os avisos desligados, a opção fica desabilitada.

## Não perturbe

O **Não perturbe** fica em Configurações → Notificações e na paleta. Ligado, o horário em que acaba aparece no
cabeçalho, e um clique nele muda ou desliga. Ele cala os avisos de fim de tarefa e de custo por 1 hora ou até
amanhã às 8h, sem mudar as configurações. Fica só neste app, em `av.dnd`.
