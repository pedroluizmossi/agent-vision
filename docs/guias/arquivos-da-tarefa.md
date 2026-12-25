# Arquivos da tarefa

Na tela da tarefa, o painel **Arquivos** mostra o que a tarefa mudou e abre os arquivos em modo de leitura ao lado
da conversa. Esta página cobre o painel, o editor, o **Pedir ao agent** e o que fica guardado entre
aberturas do app.

## Painel Arquivos

- O painel vem fechado; o botão ao lado dos detalhes abre e fecha. Em **Configurações → Editor**, **Painel de
  arquivos ao abrir uma tarefa** faz ele começar aberto.
- Fica ao lado da conversa quando há largura e abaixo dela quando não há. Arraste a divisória para mudar o
  tamanho, que fica guardado. A caixa de mensagem segue a largura da coluna da conversa.
- **Nesta tarefa** mostra o diff entre a worktree e o commit de partida, com atualização enquanto o painel
  está aberto.
- Em **Todos**, expanda a árvore para abrir um arquivo. Ela é relida ao voltar para a aba e quando um arquivo entra,
  sai ou muda de nome.
- Tarefas sem worktree abrem na pasta compartilhada e não atribuem as mudanças dessa pasta ao agent. Ver
  [Worktrees](../conceitos/worktrees.md).

## Editor

Escolher um arquivo abre uma aba no editor, que divide a área central com a conversa, com divisória
ajustável. Por padrão os dois ficam lado a lado (a conversa à esquerda, o editor junto do painel de
arquivos) e voltam a empilhar quando a janela fica estreita. Em **Configurações → Editor → Editor e
conversa** dá para escolher **Empilhados** (editor em cima, conversa embaixo).

O editor é o Monaco, o mesmo do VS Code, com realce de sintaxe, busca, minimapa e as cores do tema do app.
Ele só é carregado quando o primeiro arquivo abre.

- **Ver arquivo** mostra o conteúdo atual. **Ver diff** compara o original e a versão atual, ambos em modo de leitura.
- O arquivo aberto acompanha o agent: quando a mudança dele varia na lista, o texto e o diff são relidos, e a posição na
  página fica onde estava. Se a lista não mostra a mudança (pasta sem git ou compartilhada, arquivo ignorado pelo git ou
  ainda sem alterações, diff grande demais), o app relê a cada 4 segundos, só com o arquivo à vista.
- Se uma nova leitura falhar, o erro aparece acima do último texto lido.
- Para editar, use **Abrir no editor** no menu do arquivo. A pasta aberta é a da tarefa ou do projeto.
- O editor abre arquivos de texto UTF-8 de até 256 KiB.
- **Referenciar no chat** insere o caminho e, quando houver uma seleção no editor, o intervalo de linhas na
  próxima mensagem.

## Pedir ao agent

**Pedir ao agent** (na barra da aba, no menu de contexto do editor ou com `Ctrl+Shift+A`, `⌘⇧A` no macOS)
abre o **Delegar tarefa** no projeto do arquivo, com o prompt já começado:

- o caminho e as linhas (`` Em `src/app.ts:L10-L20`: ``), relativo à pasta do projeto mesmo numa
  worktree;
- o trecho selecionado num bloco de código;
- uma linha vazia para o pedido.

Sem seleção vai a linha do cursor. Trechos acima de 200 linhas são cortados, com aviso no próprio prompt.

## O que fica guardado

O app guarda as abas e a mensagem ainda não enviada das 40 tarefas ou projetos mais recentes
em `av.workspace`. Ao reabrir uma aba, o app lê o arquivo do disco.

**Antes de atualizar**, abra os arquivos com alterações pendentes na versão anterior e copie o
conteúdo para arquivos separados. Confira as cópias antes de fechar o app. A nova versão não
recupera rascunhos de código e pode sobrescrever o armazenamento das abas.

## Fechar o app

O desktop pede confirmação se fechar o daemon embutido interromper tarefas ou serviços.
Com o daemon externo, os processos continuam. Veja
[Daemon e app](../comecar/daemon-e-app.md).
