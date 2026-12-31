# 0100. A loja entrega plugins, e o registro de sempre os instala e aprova

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Os plugins oficiais em pasta ([My TODO](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/todo-plugin/plugin/README.md) e [Excalidraw](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/excalidraw-plugin/plugin/README.md)) vão dentro do
binário do daemon. Corrigir um deles pede uma versão do app, e o Excalidraw sozinho tem 8 MB. A [loja](0099-loja-com-catalogo-assinado.md)
já tem um catálogo assinado, mas só entregava aparência, que não executa nada.

## Decisão

- **A loja só entrega os arquivos.** O plugin vai para a mesma pasta de antes, e quem o instala, aprova e roda continua sendo o registro e o
  hospedeiro ([0011](0011-plugins-fora-do-processo-e-identidades.md)). Não há um segundo lugar para plugins nem uma segunda aprovação.
- **Instalar nunca liga.** O app abre a aprovação logo depois de instalar, e fechá-la deixa o plugin desligado.
- **O que ele pede aparece antes de baixar.** O índice assinado leva rede, permissões na API, autonomia e comando, tirados do `plugin.toml`. Ao
  receber o pacote, o daemon confere que o manifesto pede o mesmo e recusa se não pedir. Um pedido que esta versão do app não conhece tira o
  pacote da lista.
- **Um plugin vem sozinho no pacote e não tem prévia.** Experimentar rodaria o código antes da aprovação.
- **Atualizar é sempre um clique**, mesmo com **Atualizar sozinho** ligado, que vale só para aparência. A troca é com o processo parado e leva a
  `data/` e a configuração. A aprovação passa adiante só se a versão nova pede o mesmo.
- **No Windows, onde não há sandbox** ([0027](0027-linux-e-windows-nativos.md)), cada versão baixada pede a confiança de novo.
- **A loja só troca o que ela, ou o app, instalou.** O registro da loja guarda o resumo da pasta. Mudou um byte, a pasta é de quem mexeu.
- **Retirado do ar, o plugin desliga** na consulta seguinte à loja, e ligar de novo é recusado com o motivo. Nada é apagado.
- **Quem já tem um deles não percebe a troca.** O daemon reconhece pelo resumo o pacote que veio com o app, e a loja o atualiza no lugar.

## Consequências

- Na 0.41 houve dois caminhos: a loja e a cópia dentro do binário. Com o catálogo no ar, a cópia saiu, e a pasta `plugins/` também. O código, os
  testes e as telas do My TODO, do Excalidraw, do Explorador, do Git e do Pesquisar ficam no
  [agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store).
- Do que vinha no binário restam os resumos (`crates/daemon/src/plugins/distributed.json`), para a loja reconhecer quem instalou por ali. Essa lista
  não cresce.
- Instalar um deles passa a pedir internet, e o app não os atualiza mais ao subir: atualizar é um clique na loja, como nos outros.
- `av plugin catalog` e `av plugin install-official` usam a loja.
- O comando começa por um interpretador do sistema ou, desde a 0.45, é um programa do pacote. O pacote é um só e leva os dois, `bin/nome` (Linux) e
  `bin/nome.exe` (Windows). O daemon marca como executável só o que o `command` cita, e a CI da loja recompila o código e exige os mesmos bytes.
- Os oficiais compilados (GitHub, Azure DevOps e os outros) continuam no app: eles rodam no processo do daemon, e a loja não os troca.
