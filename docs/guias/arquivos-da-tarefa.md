---
id: arquivos-da-tarefa
title: Arquivos da tarefa
title_en: Task files
category: advanced
order: 50
icon: Files
keywords: [editor, arquivos]
---

# Arquivos da tarefa

Na tela da tarefa, o painel **Arquivos** mostra o que a tarefa mudou e abre os arquivos ao lado da conversa, para ler
ou editar. Esta página cobre o painel, o editor, o **Pedir ao agent** e o que fica guardado entre
aberturas do app.

## Painel Arquivos

- O painel vem fechado; o botão ao lado dos detalhes abre e fecha. Em **Configurações → Editor**, **Painel de
  arquivos ao abrir uma tarefa** faz ele começar aberto.
- Fica ao lado da conversa quando há largura e abaixo dela quando não há. Arraste a divisória para mudar o
  tamanho, que fica guardado. A caixa de mensagem segue a largura da coluna da conversa.
- **Nesta tarefa** mostra o diff entre a worktree e o commit de partida, com atualização enquanto o painel
  está aberto. No alto ficam o número de arquivos e o total de linhas.
- Abaixo dele, ou no lugar dele quando a tarefa não tem worktree, **Nesta tarefa** lista o que os agents editaram pelas ferramentas
  de edição e o git da tarefa não mostra, inclusive em outro repositório. O diff junta os trechos de cada edição, e continua lá depois
  de um commit. O que um comando mudou (`sed`, um script) não aparece. Num arquivo de outro projeto cadastrado, **Ver arquivo**
  o abre no editor do centro.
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

Com dois arquivos de mesmo nome abertos, a aba mostra também a pasta que os diferencia (`index.ts a` e `index.ts b`).

- **Ver arquivo** mostra o conteúdo atual. **Ver diff** compara o original e a versão atual, ambos em modo de leitura.
- O arquivo aberto acompanha o agent: quando a mudança dele varia na lista, o texto e o diff são relidos, e a posição na
  página fica onde estava. Se a lista não mostra a mudança (pasta sem git ou compartilhada, arquivo ignorado pelo git ou
  ainda sem alterações, diff grande demais), o app relê a cada 4 segundos, só com o arquivo à vista.
- Se uma nova leitura falhar, o erro aparece acima do último texto lido.
- **Abrir no editor**, no menu do arquivo, abre a pasta da tarefa ou do projeto no editor externo.
- O editor abre arquivos de texto UTF-8 de até 5 MiB. Acima de 256 KiB, só para ler e sem cores.
- Em leitura, um arquivo TypeScript ou JavaScript tem só as cores. Dicas e erros de sintaxe aparecem ao editar.
- **Referenciar no chat** insere o caminho e, quando houver uma seleção no editor, o intervalo de linhas na
  próxima mensagem.

### Editar um arquivo

O arquivo abre em modo de leitura. Clique em **Editar**, mude o texto e salve com `Ctrl+S` (`⌘S` no macOS) ou **Salvar**. Um ponto na aba
marca o que falta salvar, e **Parar de editar** volta à leitura. Para abrir tudo já editável, ligue
[**Abrir arquivos prontos para editar**](../referencia/configuracoes-do-app.md#editor).

- **O arquivo mudou no disco enquanto você editava** (o agent mexeu nele, por exemplo): nada é sobrescrito. As duas versões aparecem lado
  a lado, a do disco à esquerda, e você escolhe **Usar a versão do disco** ou **Manter a minha**. Manter a sua ainda pede **Salvar**.
- **O arquivo foi excluído**: a edição continua na tela, e salvar cria o arquivo de novo.
- Sem nada digitado, o arquivo em edição continua acompanhando o disco.
- Fechar a aba com alterações pergunta se é para salvar ou descartar. Trocar de aba, recarregar ou fechar o app mantém a edição.
- Links, arquivos só leitura e os maiores que 256 KiB não podem ser editados aqui. Nem o diff: volte a **Ver arquivo**.

Editar a pasta de uma tarefa em andamento mexe nos mesmos arquivos que o agent. Ele pode sobrescrever o que você salvou.

### Ver um Markdown formatado

Um arquivo `.md` abre como página, com tabelas, diagramas Mermaid e blocos de código. **Ver código** mostra o texto como foi escrito, e
**Visualizar** volta à página. Durante a edição, a página mostra o que você já digitou, mesmo sem salvar.

- Um link para outro arquivo do projeto abre numa aba, e um link `#seção` rola até ela.
- As imagens do projeto aparecem. Uma imagem de fora não é baixada: fica um cartão com o link.
- Os destaques coloridos do GitHub (`> [!NOTE]`, `TIP`, `IMPORTANT`, `WARNING`, `CAUTION`) e do Wiki.js (`{.is-info}`, `{.is-success}`,
  `{.is-warning}`, `{.is-danger}` na linha depois da citação) aparecem com a cor e o ícone de cada tipo.
- Um diagrama Mermaid largo passa da coluna do texto para continuar legível. A barra dele tem zoom, baixar, copiar e tela cheia.
- Um bloco `<details>` abre e fecha pelo título.
- Aberto numa linha, por uma pesquisa por exemplo, o arquivo mostra o código.

Para abrir sempre no código, desligue [**Abrir Markdown formatado**](../referencia/configuracoes-do-app.md#editor).

### Tamanho do texto

Segure `Ctrl` e gire a rodinha sobre o arquivo para aumentar ou diminuir o texto, de 50% a 300%. Vale para o código, o diff e o Markdown
formatado, e só para aquele arquivo: o tamanho fica guardado enquanto a aba existir. O botão com a porcentagem volta ao normal.

`Ctrl+=`, `Ctrl+-` e `Ctrl+0` fazem o mesmo pelo teclado, com o foco no arquivo. As teclas e o gesto da rodinha
[podem ser trocados](app/atalhos-e-paleta.md#mudar-as-teclas).

### Linguagem do arquivo

A linguagem vem do nome do arquivo, da extensão e, sem eles, da primeira linha, como no VS Code. Para mudar, use
[**Linguagem por nome de arquivo**](../referencia/configuracoes-do-app.md#editor).

O realce e as sugestões vêm do próprio Monaco. Ele não conhece os tipos dos outros arquivos do projeto: isso depende dos servidores de
linguagem do VS Code, que o app não roda.

## Explorador de arquivos

Para navegar por qualquer projeto sem abrir uma tarefa, instale pela [Loja](app/loja.md#plugins) o plugin
[Explorador de arquivos](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/explorer-plugin/plugin/README.md). Ele abre os arquivos no editor do centro, ao lado da tela em que você está.
Com um espaço de trabalho, mostra os projetos dele juntos, cada um como uma raiz.

## Ver o git dos projetos

O plugin [Git](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/git-plugin/plugin/README.md), também da Loja, mostra as mudanças e o grafo dos commits. Num espaço de trabalho, cada repositório é um
grupo. Ele acompanha o Explorador: a pasta ou o espaço que você escolher num vale no outro.

Em **Espaço atual** ou **Projeto atual**, os painéis mostram o que você escolheu por último: o espaço de trabalho do topo ou a conversa aberta.
Trocar o espaço muda o painel na hora, mesmo com uma conversa de outro projeto na tela; abrir outra conversa de fora do espaço mostra o projeto dela.

## Pesquisar no projeto

Para achar e substituir texto em todos os arquivos, como no Search do VS Code, instale pela Loja o plugin
[Pesquisar](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/search-plugin/plugin/README.md).
Ele pesquisa num projeto, num espaço de trabalho ou em todos os projetos.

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
em `av.workspace`. Ao reabrir uma aba, o app lê o arquivo do disco. As edições por salvar ficam em `av.drafts`, neste
navegador ou app: elas não chegam ao daemon nem ao agent até você salvar. Com o app aberto em mais de uma janela do
navegador, todas mostram as mesmas edições, e uma não apaga as da outra.

## Fechar o app

Com tarefas ou serviços rodando, o desktop pergunta se eles continuam ou param. Veja
[Ao fechar a janela](../comecar/daemon-e-app.md#ao-fechar-a-janela).
