# 0098. O app entrega o kit de interface às telas de plugin

- **Status:** aceita
- **Data:** 2026-12-30

## Contexto

A tela de um plugin roda num iframe sem rede e sem acesso ao app ([0010](0010-telas-secundarias-sob-demanda.md) e
[extensões](../../referencia/extensoes.md#interfaces-ui)). Quem queria uma tela com a cara do app tinha dois caminhos: escrever à mão botões,
menus, diálogos, avisos e a ponte JSON-RPC, ou montar um pacote com React e um build. Os dois repetem o mesmo código em cada plugin,
e o primeiro costuma errar no teclado e no foco.

## Decisão

- **A tela pede, o app entrega.** Com `<meta name="agent-vision-ui" content="1">`, o `McpAppHost` põe na página, antes dos scripts dela, um
  script com os web components do ui-sdk, o estilo deles e a ponte `av`.
- **O kit é do app, e não do plugin.** Ele sai do mesmo `@ui-sdk` que o app usa (`app/src/plugin-kit`), montado num arquivo só por
  `app/build/plugin-kit.ts` e carregado quando a primeira tela pede. O plugin leva só o HTML dele.
- **O número é um contrato.** O ui-sdk ainda é beta. Uma mudança incompatível nas tags ou na ponte vira a versão 2, e a 1 continua.
- **O isolamento não muda.** O kit entra pelo mesmo `postMessage` que já levava o HTML. A CSP, a origem opaca e as permissões são as de antes.
- **É opcional.** Uma tela sem a linha recebe o HTML como sempre, e um pacote próprio em React continua valendo.

## Consequências

- `av plugin new --contributes screen` gera uma tela pronta nas três linguagens, sem build.
- O kit pesa no app, e não em cada plugin. Só carrega para quem usa.
- Subir a versão do ui-sdk passa a afetar plugins de fora: confira a tela do modelo e a do Navegador antes.
- A tela do Navegador usa o kit. O Todo não precisa, porque usa blocos que o app desenha. O Excalidraw fica com o pacote dele: a tela é
  o editor inteiro em React, e refazer o arquivo de 8 MB só pelos botões da barra não compensa.
- Listas com milhares de linhas não foram medidas com a `ui-tree`.
