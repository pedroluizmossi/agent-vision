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

## Coveiro: o que já morreu

Com o tempo, a fila junta tarefas que ninguém vai mesclar. O botão do corvo, no alto da janela (ou a ação **Coveiro** na paleta), examina todas as que
estão em revisão com a worktree aberta e as separa em grupos, cada uma com o motivo, os commits e arquivos que tem, o projeto e a idade. O tamanho da pasta aparece
se a lista de [Worktrees abertas](manutencao.md#worktrees-abertas) já o mediu.

| Grupo | O que quer dizer | Vem marcada |
| --- | --- | --- |
| **Sem mudanças** | nenhum commit e nenhum arquivo mudado | sim |
| **Já entrou** | o git prova: mesclar não mudaria nada na branch, ou ela tem um commit com a mesma mudança | sim, se a branch é a principal do projeto ou a escolhida no envio |
| **Nada mais aqui para recuperar** | a pasta e a branch sumiram | sim |
| **Provavelmente entrou** | 95% ou mais das linhas acrescentadas já estão nos mesmos arquivos. É um indício: as linhas removidas não são comparadas | não |
| **Sem a pasta** | a pasta sumiu, e a branch ficou | não |
| **Duvidosa** | nada mostra que o trabalho entrou, sobrou algo fora de um PR mesclado ou não deu para ler | não |
| **Encerra sozinha** | entregue por um [PR mesclado](../../conceitos/worktrees.md#quando-o-pull-request-é-mesclado) | não dá para marcar |
| **Não mexer** | alguém ainda usa a worktree, ou a tarefa que a delegou ainda trabalha | não dá para marcar |

A que faz parte de um plano ou de um workflow também não vem marcada. A comparação usa as branches como estão neste computador: se o projeto está
atrasado, rode `git fetch` antes.

### Descartar as marcadas

**Descartar** pede confirmação e apaga a worktree e a branch de cada uma, como o descarte comum: a conversa fica para leitura, mas não continua. Antes de cada
uma, o daemon examina de novo e salva um `.patch` com os commits, o que não foi commitado, os arquivos novos e os binários. A que mudou, está em uso
ou não teve a cópia salva fica como estava, e as outras seguem. No fim, a tela diz o que houve com cada uma e onde ficou a cópia.
Se a worktree saiu e só a gravação na tarefa falhou (disco cheio, por exemplo), a cópia fica, e a tarefa volta em "nada mais aqui para recuperar".

Os arquivos que o git ignora, como um `.env` editado, **não entram na cópia**. A tarefa que tem um só dela nunca vem marcada, e a confirmação diz os nomes.
As pastas ignoradas inteiras, como `target` e `node_modules`, somem sem aviso.

Para trazer um trabalho de volta, crie uma branch no commit que está no começo do arquivo e rode `git apply --binary <arquivo>`. As cópias ficam em
`discarded`, na [pasta de dados](../../conceitos/armazenamento.md), até você apagá-las.

### Pedir um laudo

Marque até 10 tarefas em **Provavelmente entrou** ou **Duvidosa** e use **Pedir laudo**. Um agent lê o diff e o projeto, sem poder mudar nada, e responde
"já entrou", "superada", "ainda vale" ou "não sei", com a prova. Você escolhe o [nível](../niveis-de-modelo.md) leve ou médio, e **isso gasta do seu plano**. O laudo aparece na
linha da tarefa e não muda a marca nem descarta nada.

## Subtarefas que não mudaram nada

Uma subtarefa que termina sem nenhum commit nem arquivo novo sai da fila sozinha, um dia depois de ela e a tarefa que a delegou terminarem. Ela vai para
concluída com a worktree aberta, então dá para continuar a conversa. Os motivos estão na decisão
[0124](../../contribuir/decisoes/0124-coveiro-triagem-das-worktrees-paradas.md).

## Como o conflito é conferido

O daemon simula o merge em memória, sem gravar no repositório, no índice ou nas pastas, e inclui o que ainda
não foi commitado na worktree. A conferência roda quando a janela abre, a cada 30 segundos enquanto ela está
aberta, quando um turno termina e no botão de atualizar, nas 50 worktrees mais novas. O projeto pode mudar
depois dela: o merge confere de novo e recusa se houver conflito.

A API está em [API REST](../../referencia/api-rest.md).
