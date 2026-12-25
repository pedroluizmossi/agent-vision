# 0064. As novidades de cada versão dentro do app

- **Estado:** aceita
- **Data:** 2026-12-25
- Completa a [0062](0062-atualizacao-pelo-app-e-pela-cli.md).

## Contexto

A versão em uso só aparecia em **Configurações → Sistema**. O changelog era um link para o GitHub dentro do diálogo de atualização,
que só abre quando há versão nova: quem já tinha atualizado não achava as notas no app.

## Decisão

- **A versão fica no cabeçalho e abre as Novidades**, com as notas, a procura e a atualização no mesmo lugar.
- **As notas vêm da release do GitHub, pelo daemon** (`GET /api/update/releases`). Ele só consulta quando o app pede, guarda a
  resposta em memória, e `AV_UPDATE_URL=0` desliga junto com a procura.
- **As notas são texto de fora.** O endereço de cada release é montado da versão validada, o texto tem teto, e as imagens viram
  cartões com link, como nos work items.
- **Uma versão pulada só perde o botão.** O ponto no ícone e as Novidades continuam oferecendo.
- **O app diz quando ele e o daemon estão em versões diferentes.** Antes, só a CLI avisava.

## Alternativas descartadas

- **Só links para a página Novidades do site.** Tira a pessoa do app para saber o que ela já tem instalado.
- **Notas embutidas em cada versão.** Funcionam sem internet, mas não mostram as da versão nova, que é quando elas mais servem.
- **O app pedir direto ao GitHub.** Exigiria abrir a política de conteúdo da janela para outro endereço.

## Consequências

- Sem internet, ou no limite de consultas do GitHub, a janela mostra as últimas notas lidas ou o link.
- Corrigir as notas de uma release já publicada chega ao app em até 6 horas, ou na hora com **Procurar atualização**.
