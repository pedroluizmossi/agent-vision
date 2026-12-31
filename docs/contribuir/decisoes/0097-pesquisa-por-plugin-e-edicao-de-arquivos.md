# 0097. Pesquisa por plugin e a volta da edição de arquivos

- **Estado:** aceita e implementada
- **Data:** 2026-12-30
- Completa a [0095](0095-explorador-de-arquivos-por-plugin.md), que deixava todo o conteúdo dos arquivos só com o token mestre.

## Contexto

Faltava o Search do VS Code: achar e substituir texto no projeto inteiro. Faltava também mudar um arquivo sem sair do app. A edição pelo
Monaco existiu e saiu no #113, para simplificar. Com o Explorador e a pesquisa, abrir um arquivo só para trocar uma linha virou rotina.

## Decisão

1. **A pesquisa é um plugin oficial, e quem lê os arquivos é o daemon.** O plugin manda o texto e recebe as linhas. Ele segue sem montar a
   pasta do projeto e sem rede.
2. **Dois escopos novos, separados dos de nomes.** `files:search` devolve as linhas encontradas, e `files:replace` troca o texto delas. Quem
   aprova `files:search` deixa o plugin ler o texto: uma expressão como `.` encontra todas as linhas.
3. **O que o git ignora fica de fora dos dois**, inclusive um `.env` ignorado. É a lista que o `@arquivo` já usa. E quem pesquisa não muda essa
   lista: a troca recusa o `.gitignore`, e um token ou plugin com `files:search` não renomeia, move nem exclui, mesmo com `files:write`. Sem isso,
   bastaria tirar o `.env` do `.gitignore` ou mudar o nome dele para ler o que está dentro.
4. **Substituir exige ter visto.** O pedido leva a revisão de cada arquivo e o número de cada ocorrência. Se o arquivo mudou desde a
   pesquisa, ele não é tocado, e a resposta diz qual foi.
5. **Editar é do app, com o token mestre.** O arquivo abre em leitura, e o botão **Editar** libera o texto. Salvar também leva a revisão lida:
   se um agent mudou o arquivo no meio, o daemon recusa com `409` e a tela mostra as duas versões.
6. **Toda gravação troca o arquivo de uma vez.** O texto vai para um temporário ao lado, com as mesmas permissões, que toma o lugar do
   original. Nada segue link nem entra no `.git`.

## Alternativas descartadas

- **Rodar o `ripgrep`.** Seria mais um binário a instalar ou a embutir, e ele abre os caminhos por nome, seguindo o que um agent trocar no meio.
- **Usar a `grep-searcher`, o motor do `ripgrep` como biblioteca.** Medida em 2026-12-31 em 17 mil arquivos, empatou com a busca daqui na maioria dos
  casos e ganhou até 40 ms em outros. Em troca, traz mais dependências e perde ocorrências com `\z` ou com um `\r` no meio da linha.
- **Dar ao plugin a leitura e a gravação de um arquivo inteiro.** Serviria à pesquisa, e a qualquer outra coisa também.
- **Abrir todo arquivo já em edição.** O arquivo acompanha o agent enquanto ninguém digita. Quem prefere assim liga **Abrir arquivos prontos
  para editar**.

## Consequências

- A pesquisa é linha a linha: uma expressão não atravessa a quebra de linha. A crate `regex` não tem `lookahead` nem referência a grupo na
  busca, em troca de nunca travar com uma expressão ruim.
- Não há desfazer da substituição no app. A tela confirma antes de substituir tudo, e o git mostra o que mudou.
- Entre a última conferência e a troca do arquivo sobra um instante em que outro programa pode gravar e perder a mudança.
