# 0124. O Coveiro diz o que já morreu na revisão, e só a pessoa descarta

- **Estado:** aceita
- **Data:** 2027-01-01

## Contexto

A fila de revisão junta tarefas que ninguém vai mesclar: a subtarefa que não mudou nada, o trabalho que entrou por outro caminho, a pasta que alguém
apagou à mão. A [0121](0121-worktree-entregue-e-build-das-paradas.md) encerra sozinha a que um pull request mesclado levou inteira, e deixa as
outras como estão. Para estas, a pessoa precisava abrir uma por uma.

## Decisão

1. **A triagem só informa, e não usa IA nem rede** (`git/triage.rs`, `manager/triage.rs`). Ela separa as tarefas em revisão em grupos, com o motivo e os
   números. O que um pull request levou é o que a 0121 já gravou.
2. **"Já entrou" é prova do git**: mesclar agora não mudaria a branch de destino, ou ela tem um commit com o mesmo patch. Linhas parecidas são um
   indício, e a tela mostra a porcentagem. Erro ao ler é dúvida.
3. **"Não mexer" é o critério da 0121** (`parked` e `engaged`), mais quem delegou ainda trabalhando. Não há um segundo.
4. **Só sai o que a pessoa marcou e confirmou.** Vêm marcadas a sem mudanças, a que já entrou na branch principal ou na escolhida no envio, e a que
   não tem mais pasta nem branch. Nunca vem marcada a que tem um arquivo ignorado só dela, nem a de um plano ou de um workflow.
5. **A cópia vem antes**, num patch por tarefa em `<dados>/discarded`. Ela é aplicada na base, em memória, e precisa dar a mesma árvore. Sem a cópia, a
   tarefa fica. Com a worktree ocupada, tudo é examinado de novo, e um conteúdo diferente do que a pessoa viu não é descartado.
6. **O que o git ignora não vai para a cópia**, que poderia levar um segredo para outra pasta. A tela diz os nomes, nunca o conteúdo.
7. **O laudo de um agent é pedido à parte** e nunca descarta. É uma tarefa comum, só de leitura, no nível leve ou médio, que roda na pasta do projeto e
   recebe o diff no pedido.
8. **A subtarefa sem nada sai da fila sozinha, com a worktree de pé** (`TaskWorktree.unchanged`): sem commit, sem arquivo solto nem ignorado, parada, e um
   dia depois de ela e quem a delegou terminarem. A tarefa fica concluída. Uma mensagem a põe para trabalhar como antes, e um arquivo que apareça na
   pasta a devolve à fila.

## Alternativas descartadas

- **Descartar sozinho o que é certo.** A pessoa perderia a conversa sem ter pedido. A 0121 só faz isso com a entrega provada.
- **Encerrar a worktree da subtarefa vazia.** Libera a pasta, mas impede de continuar a conversa. Mudar só o estado resolve a fila.
- **Um formato de commits (`git format-patch`) na cópia.** Um merge no meio não cabe nele. O patch único junta tudo, e o começo dele lista os commits.
- **Rodar o laudo na worktree examinada.** A tarefa passaria a estar em uso, e um erro de permissão mexeria no que está sendo julgado.

## Consequências

- A subtarefa vazia continua ocupando a pasta dela até ser descartada em **Worktrees abertas**, ou apagada.
- As cópias não têm prazo: quem quer o espaço apaga a pasta `discarded`.
- A branch principal vale como está neste computador. Um projeto sem `git fetch` recente mostra como duvidoso o que já entrou no remoto.
- Uma worktree com um repositório dentro, ou com a branch e a pasta em históricos diferentes, não tem cópia fiel e não sai pelo Coveiro.
