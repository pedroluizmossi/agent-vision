# 0121. A worktree entregue por um pull request se encerra, e o build das paradas é apagado

- **Estado:** aceita
- **Data:** 2027-01-01

## Contexto

Uma tarefa que termina bem fica em revisão até alguém mesclar ou descartar a worktree. Quem trabalha por pull request mescla no serviço, e a tarefa
continuava em revisão para sempre, com a pasta aberta. Cada worktree de um projeto Rust ainda guarda um `target` de vários GB, e com
algumas dezenas delas o disco enche.

A [0038](0038-pull-request-da-tarefa.md) dizia que o daemon não apaga a worktree por conta do estado do pull request: um estado remoto não diz se
sobrou trabalho local. O motivo continua certo. O que dá para conferir é outra coisa: se o trabalho local está inteiro no que foi mesclado.

## Decisão

1. **A worktree é encerrada sozinha só quando o trabalho está comprovadamente num pull request mesclado** (`manager/delivered.rs`). O último commit dela é
   o commit de origem do pull request, ou um ancestral dele. Nada está fora de um commit, também os arquivos ignorados que não existem iguais no
   projeto. Nenhum pull request criado pela tarefa está aberto, e ninguém usa a pasta. Revê o item 6 da 0038.
2. **Na dúvida, fica como está.** Consulta que falhou, commit que não está no repositório local e operação do git pela metade não encerram nada.
3. **A rede vem antes da trava.** Com a worktree ocupada, o commit, os arquivos e o estado são lidos de novo e precisam ser os mesmos.
4. **O pull request é procurado também pela branch.** Quem o abre muitas vezes é a tarefa que delegou, e a que fez o trabalho não o tem nos vínculos.
   O provedor ganha `state` em `pulls/find`.
5. **O que sobrou é dito.** Com um pull request mesclado e commits ou arquivos fora dele, a tarefa mostra quantos, e a pessoa decide.
6. **Passo de workflow e entrega de plano ficam de fora:** têm o próprio fechamento.
7. **O build das worktrees paradas é apagado** (`manager/build_cleanup.rs`), por uma tabela de regras que hoje só tem o `target` do Cargo. A pasta muda de
   nome para uma lixeira com a worktree ocupada e é apagada depois, sem prender a tarefa.
8. **As duas opções nascem ligadas**, o build com prazo de 1 dia. O encerramento só apaga o que já foi entregue, e o build volta com um comando.

## Alternativas descartadas

- **Encerrar com o primeiro pull request mesclado.** Uma tarefa pode abrir vários, e a pasta sairia com o trabalho dos outros.
- **Comparar com a branch de destino.** Com squash, o commit da tarefa nunca chega a ela, e a worktree nunca encerraria.
- **Olhar só os pull requests ligados à tarefa.** O aberto pela tarefa que delegou ficaria de fora, que é o caso mais comum da orquestração.
- **Limpar `node_modules` também.** Ocupa pouco perto do `target` e precisa de rede para voltar.

## Consequências

- O publicado pelo botão **Abrir pull request** sai pela API com um commit próprio, e os arquivos continuam soltos na worktree. Esse caso não é
  provado pelo commit, então a worktree continua aberta até a pessoa descartar.
- Se o serviço acrescentou um commit que não foi trazido para cá (**Update branch**), não há como comparar, e a worktree fica.
- Depois de encerrada, o diff da tarefa depende do commit que ficou sem branch. Quando o git o recolher, o diff deixa de abrir.
- O primeiro build depois da limpeza recomeça do zero.
- Uma pasta de build nova entra em `RULES`, com um arquivo dentro e um ao lado que a identifiquem.
