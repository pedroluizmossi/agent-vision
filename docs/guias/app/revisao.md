---
id: revisao
title_en: Review
category: work
order: 30
icon: FileDiff
panels: ["review"]
---

# Revisão

Pressione `Alt+7` para ver as decisões pendentes em todos os projetos. A janela **Revisão**
também abre pelo botão na faixa da direita ou pela ação **Mostrar ou ocultar a janela Revisão**
na paleta. Você pode movê-la como as outras janelas de ferramentas.

O número no botão soma as tarefas em revisão e as bloqueadas. As listas e o número incluem subtarefas só com
**Contar subtarefas** ligado, também as delegadas por um [chat](chat.md).

## O que aparece

| Seção | O quê | Ações |
| --- | --- | --- |
| **Prontas para revisar** | tarefas concluídas com a worktree aberta, com as linhas alteradas e o custo | **Ver diff** abre a [revisão](tarefa.md), onde dá para comentar e descartar; **Mesclar** |
| **Ainda não dá para mesclar** | as que têm conflito com a branch do projeto, as que sobrescreveriam mudanças locais e aquelas cuja worktree não deu para ler | **Ver diff**; no conflito, **Pedir correção** continua a tarefa com a lista dos arquivos |
| **Bloqueadas** | tarefas com entrega de subtarefa retida | o nome abre a tarefa |
| **Falharam** | as de hoje, as dos últimos 7 dias ou nenhuma (**Falhas na Revisão**, em Configurações → Geral); a que já foi reenviada sai | **Reenviar** |
| **Arquivos mudados por mais de uma tarefa** | caminhos que duas ou mais worktrees abertas do mesmo repositório mudaram, inclusive de tarefas rodando | o id abre a tarefa |

Mesclar, pedir correção e reenviar pedem confirmação; os dois últimos gastam do seu plano.

## Como o conflito é conferido

O daemon simula o merge em memória, sem gravar no repositório, no índice ou nas pastas, e inclui o que ainda
não foi commitado na worktree. A conferência roda quando a janela abre, a cada 30 segundos enquanto ela está
aberta, quando um turno termina e no botão de atualizar, nas 50 worktrees mais novas. O projeto pode mudar
depois dela: o merge confere de novo e recusa se houver conflito.

A API está em [API REST](../../referencia/api-rest.md).
