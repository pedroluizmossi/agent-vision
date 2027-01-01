# 0095. Explorador de arquivos por plugin, com escopos só de nomes

- **Estado:** aceita e implementada
- **Data:** 2026-12-30
- A [0097](0097-pesquisa-por-plugin-e-edicao-de-arquivos.md) dá escopos próprios à pesquisa no texto.
- Desde 2027-01-01, o `side` da decisão 5 é só o lado inicial: cada tela tem lugar próprio nas faixas, e há uma janela de plugins também embaixo.
- Completa a [0011](0011-plugins-fora-do-processo-e-identidades.md) e a [0085](0085-interface-do-plugin-fica-no-painel.md).

## Contexto

Faltava uma árvore de arquivos como a do VS Code: ver qualquer projeto, abrir um arquivo ao lado da conversa, criar, renomear e excluir.
Ela não podia pesar no app de quem não a usa. O Monaco não resolve: ele é só o editor. No VS Code, o explorador, o sistema de arquivos e
os ícones são do resto do programa.

Os plugins não alcançavam arquivos: toda rota deles era só do token mestre.

## Decisão

1. **O explorador é um plugin oficial**, instalado à parte. O app e o daemon ganham só peças que qualquer plugin pode usar, sem `if` por id.
2. **Dois escopos, e nenhum dá o conteúdo.** `files:read` lista nomes, pastas e o estado no git. `files:write` cria vazio, renomeia, move
   e manda para a lixeira. Ler e gravar texto continua só do token mestre.
3. **Quem abre o arquivo é o app.** O painel manda `open-file` com o projeto e o caminho, e o app confere os dois, exige o foco no painel
   e lê o arquivo com a permissão dele.
4. **Mudar nomes nunca destrói.** Renomear não troca o que existe, excluir vai para a lixeira e, se ela falhar, nada é apagado. Tudo passa
   por `av_core::nofollow`, que não segue links, e recusa o `.git`.
5. **Uma janela de plugins de cada lado**, escolhida por `side` no manifesto. Abrir uma tela troca a que estava ali; arrastar o botão dela para cima da outra
   empilha as duas, para ver os arquivos e o git juntos.
6. **O editor do centro não remonta a tela.** Abrir ou fechar um arquivo mantém o rascunho e a rolagem da conversa.
7. **A linguagem segue a regra do VS Code** (associação do usuário, nome, extensão, primeira linha), sobre as linguagens que o Monaco registra.

## Alternativas descartadas

- **Janela fixa no app.** Pesaria para todos e prenderia o visual ao ciclo de versões do app.
- **Dar ao plugin a leitura do conteúdo.** Uma tela de nomes não precisa dela, e um plugin com rede poderia mandar o código para fora.
- **Rodar os servidores de linguagem do VS Code** para ter tipos entre arquivos. É outro porte de consumo, para um editor só de leitura.

## Consequências

- Um plugin com `files:write` pode reorganizar um projeto inteiro. A aprovação mostra o escopo, e a lixeira permite voltar.
- O nome de um arquivo pode ser sensível. Quem aprova `files:read` mostra ao plugin todos os nomes dos projetos liberados a ele.
- No Windows, renomear confere antes se o destino existe, com uma janela curta entre conferir e mudar.
