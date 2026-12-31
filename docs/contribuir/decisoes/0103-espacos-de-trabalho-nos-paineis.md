# 0103. Espaços de trabalho nos painéis de arquivos e no formato do VS Code

- **Estado:** aceita e implementada
- **Data:** 2026-12-30
- Completa a [0095](0095-explorador-de-arquivos-por-plugin.md), a [0096](0096-grafo-do-git-por-plugin.md) e a [0097](0097-pesquisa-por-plugin-e-edicao-de-arquivos.md), em que cada tela mostrava um projeto por vez.

## Contexto

Quem trabalha com o front e o back juntos já os reúne num espaço de trabalho do app. Os painéis de arquivos não o conheciam, e cada um
guardava a própria pasta: trocar no Explorador deixava o Git no repositório anterior. No VS Code, o mesmo conjunto fica num arquivo
`.code-workspace`.

## Decisão

1. **O espaço de trabalho é o do app.** Os painéis leem os mesmos projetos do seletor do topo, sem uma lista própria.
2. **A escolha do Explorador e do Git é uma só, e quem a guarda é o app.** O painel avisa a mudança, e o app a entrega aos outros no contexto.
   Os dois ocupam o mesmo lugar na tela, então o que está fechado precisa achar a escolha ao abrir. `null` quer dizer seguir o app.
   Junto vai um número que muda com os projetos e os espaços: um espaço editado num painel aparece nos outros.
3. **O Pesquisar tem a sua escolha.** Só ele procura em todos os projetos, e uma busca ampla não deve mudar a árvore nem o grafo.
4. **O `.code-workspace` é entrada e saída, não a fonte.** O espaço continua no banco. Exportar por cima de um arquivo pede confirmação e
   troca só `folders`. As rotas são só do token mestre, porque leem e gravam fora dos projetos.
5. **A pesquisa em vários projetos é uma sequência de pesquisas de um.** O plugin não ganha rota nem escopo novo, cada resposta cabe no
   limite do protocolo, e o projeto que falha não esconde os outros.

## Alternativas descartadas

- **Os plugins conversarem entre si.** O Git dependeria de o Explorador estar instalado e aberto.
- **Usar o recorte do topo do app como escolha.** Olhar outra pasta no Explorador filtraria também as tarefas, o quadro e o uso.
- **Manter o arquivo e o espaço em sincronia.** O app disputaria o arquivo com o VS Code e perderia os comentários a cada mudança.
