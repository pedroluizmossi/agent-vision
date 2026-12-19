# Arquivos da tarefa

Na tela da tarefa, o painel **Arquivos** mostra o que a tarefa mudou e abre os arquivos num editor ao lado
da conversa. Esta página cobre o painel, o editor, o **Pedir ao agent** e o que fica guardado entre
aberturas do app.

## Painel Arquivos

- O painel vem fechado; o botão ao lado dos detalhes abre e fecha. Em **Configurações → Editor**, **Painel de
  arquivos ao abrir uma tarefa** faz ele começar aberto.
- Fica ao lado da conversa quando há largura e abaixo dela quando não há. Arraste a divisória para mudar o
  tamanho, que fica guardado. A caixa de mensagem segue a largura da coluna da conversa.
- **Nesta tarefa** mostra o diff entre a worktree e o commit de partida, com atualização enquanto o painel
  está aberto.
- Em **Todos**, expanda a árvore para abrir um arquivo.
- Tarefas sem worktree abrem na pasta compartilhada e não atribuem as mudanças dessa pasta ao agent. Ver
  [Worktrees](../conceitos/worktrees.md).

## Editor

Escolher um arquivo abre uma aba no editor, que divide a área central com a conversa, com divisória
ajustável. Por padrão os dois ficam lado a lado (a conversa à esquerda, o editor junto do painel de
arquivos) e voltam a empilhar quando a janela fica estreita. Em **Configurações → Editor → Editor e
conversa** dá para escolher **Empilhados** (editor em cima, conversa embaixo).

O editor é o Monaco, o mesmo do VS Code, com realce de sintaxe, busca, minimapa e as cores do tema do app.
Ele só é carregado quando o primeiro arquivo abre.

- Um arquivo alterado abre no diff lado a lado (original à esquerda, atual à direita, editável); arquivos
  novos abrem direto para editar. **Editar** e **Ver diff** alternam entre os dois.
- Cada aba guarda o rascunho e o histórico de desfazer até ser fechada.
- O editor abre arquivos de texto UTF-8 de até 256 KiB.
- **Salvar arquivo** ou `Ctrl+S` (`⌘S` no macOS) grava. Se o arquivo tiver mudado no disco, o editor
  mostra a versão atual para comparar com sua edição antes de uma nova tentativa.
- **Referenciar no chat** insere o caminho e, quando houver uma seleção no editor, o intervalo de linhas na
  próxima mensagem.
- Fechar a aba de um arquivo com alterações por salvar pergunta antes (**Salvar**, **Descartar** ou
  **Cancelar**).

## Pedir ao agent

**Pedir ao agent** (na barra da aba, no menu de contexto do editor ou com `Ctrl+Shift+A`, `⌘⇧A` no macOS)
abre o **Delegar tarefa** no projeto do arquivo, com o prompt já começado:

- o caminho e as linhas (`` Em `src/app.ts:L10-L20`: ``), relativo à pasta do projeto mesmo numa
  worktree;
- o trecho selecionado num bloco de código;
- uma linha vazia para o pedido.

Sem seleção vai a linha do cursor. Trechos acima de 200 linhas são cortados, com aviso no próprio prompt.

## O que fica guardado

As abas abertas, os rascunhos não salvos e a mensagem ainda não enviada de cada tarefa (e de cada projeto,
nas sessões locais) ficam guardados no navegador (`av.workspace`) e voltam ao reabrir o app.

- Se o arquivo mudou no disco enquanto isso (um agent editou), o editor mostra a versão do disco antes de
  deixar salvar, como no conflito ao salvar.
- Rascunho nunca sai por idade. Acima de 40 tarefas, saem primeiro as que não têm rascunho.
- Um rascunho grande demais (mais de 1 milhão de caracteres, ou além de 3 milhões no total) fica só na
  memória, marcado com ○ na aba em vez de ●.

## Fechar o app

No app desktop, fechar a janela pergunta antes só quando há algo a perder: rascunhos que ficaram só na
memória ou tarefas rodando no daemon embutido (o que sobe com o app e termina com ele). Com o daemon de
fora (`av daemon`), as tarefas continuam e o app fecha direto. Ver
[Daemon e app](../comecar/daemon-e-app.md).
