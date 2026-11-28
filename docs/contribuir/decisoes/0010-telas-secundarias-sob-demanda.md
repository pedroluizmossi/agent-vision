# 0010. Telas secundárias carregadas sob demanda

- **Estado:** aceita
- **Data:** 2026-11-24 (commit `0a7b780`)

## Contexto

Com o editor Monaco, o xterm.js, o Shiki e as telas todas no mesmo pacote, o pedaço principal do app
tinha 2,7 MB, carregado inteiro na abertura, mesmo para quem só olha a visão geral.

## Decisão

As telas secundárias (quadro, busca, comparar, ao vivo, tarefas, projeto, sessão, uso, terminal) entram
no `router.tsx` por `lazyScreen`, carregadas quando a rota abre. As bibliotecas da abertura ficam em
pedaços separados (`codeSplitting.groups` no `vite.config.ts`: react, tanstack, ui-sdk, i18n, markdown,
html-parser).

## Consequências

- No commit, o pedaço principal caiu de 2,7 MB para 395 kB, e a abertura passou a carregar 2,2 MB em vez
  de 2,7 MB.
- Não ponha nos grupos do `vite.config.ts` o que só carrega sob demanda (Monaco, xterm, linguagens do
  Shiki): viraria carga da abertura.
- Componentes pequenos usados na abertura que puxariam uma biblioteca grande ficam em arquivo próprio
  (por exemplo, `OpenTerminalButton`, para não puxar o xterm). Janelas que usam o xterm (Serviços, painel
  inferior) também são carregadas com `lazy`.
