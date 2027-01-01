import fs from "node:fs";
import { createRequire } from "node:module";
import type { Plugin } from "vite";

/**
 * O `web.css` do ui-sdk sem as regras que fazem o navegador recalcular a página inteira.
 *
 * O Chromium junta num conjunto só o que está abaixo de todo `:has()` que não é do próprio alvo (`x:has(y) > z`). Basta uma dessas
 * regras terminar em `[data-slot]` para cada elemento que entra na página invalidar todos os que têm esse atributo, mesmo sem
 * nenhum `x` na tela. Com muitas conversas abertas, era a maior parte do quadro (docs/contribuir/consumo-de-recursos.md).
 *
 * Cada troca abaixo casa com os mesmos elementos, com a mesma especificidade (`:not(._)` só a completa), escrita por irmão ou filho.
 * Trecho que não existe mais no pacote é erro: ao atualizar o ui-sdk, reveja a troca. Vale só para a folha do app; as telas de
 * plugin usam o pacote como ele é, porque nelas cada peça vem dentro de uma tag `<ui-…>`.
 */
type Swap = { why: string; from: string; to: string };
/** Um trecho que sai inteiro, de `from` até antes de `until`. */
type Drop = { why: string; from: string; until: string };

/** As peças que o app não usa: as regras delas saem inteiras. `narrow-has.test.ts` falha se alguém passar a usar. */
export const UNUSED = ["date-picker", "otp-input"];

const field = ':not([data-slot="field"]):not(._)';

const SWAPS: (Swap | Drop)[] = [
  {
    why: "Rótulo com caixa, opção ou chave dentro: o controle alinha com a primeira linha do texto.",
    from: `    /* Centers the control on the first line, so a long label wraps under its text. */
    & > :is([data-slot="checkbox"], [data-slot="radio"]) {
      margin-block-start: calc((1lh - 1rem) / 2);
    }

    & > [data-slot="switch"] {
      margin-block-start: calc((1lh - 1.125rem) / 2);
    }
  }
`,
    to: `  }

  :is(label, [data-slot="label"]):not(._) > :is([data-slot="checkbox"], [data-slot="radio"]) {
    margin-block-start: calc((1lh - 1rem) / 2);
  }

  :is(label, [data-slot="label"]):not(._) > [data-slot="switch"] {
    margin-block-start: calc((1lh - 1.125rem) / 2);
  }
`,
  },
  {
    why: "Combobox com o botão logo depois do campo: o botão fica por cima do fim do campo.",
    from: `    & > :is([data-slot="combobox-input"], ui-combobox-input) {
      flex: 1;
      min-width: 0;
    }

    & > [data-slot="combobox-input"],
    & > * > [data-slot="combobox-input"] {
      padding-inline-end: calc(var(--ui-spacing) * 8);
    }

    & > [data-slot="combobox-trigger"],
    & > * > [data-slot="combobox-trigger"] {
      position: relative;
      width: calc(var(--ui-spacing) * 8);
      margin-inline-start: calc(var(--ui-spacing) * -8);
      padding: 0;
      border-color: transparent;
      background: transparent;

      &:hover:not([data-disabled]) {
        background: transparent;
      }
    }
  }
`,
    to: `  }

  ${field} > [data-slot="combobox-input"]:has(+ [data-slot="combobox-trigger"]) {
    flex: 1;
    min-width: 0;
    padding-inline-end: calc(var(--ui-spacing) * 8);
  }

  ${field} > [data-slot="combobox-input"] + [data-slot="combobox-trigger"] {
    position: relative;
    width: calc(var(--ui-spacing) * 8);
    margin-inline-start: calc(var(--ui-spacing) * -8);
    padding: 0;
    border-color: transparent;
    background: transparent;

    &:hover:not([data-disabled]) {
      background: transparent;
    }
  }
`,
  },
  {
    why: "Campo de número sem os botões de mais e menos: ele ocupa a caixa toda.",
    from: `  [data-slot="number-input-group"]:not(
      :has(
        [data-slot="number-input-decrement"],
        [data-slot="number-input-increment"]
      )
    )
    [data-slot="number-input-control"] {
`,
    to: `  [data-slot="number-input-group"]
    [data-slot="number-input-control"]:not(
      [data-slot="number-input-decrement"] ~ *,
      [data-slot="number-input-increment"] ~ *,
      :has(~ :is([data-slot="number-input-decrement"], [data-slot="number-input-increment"]))
    ) {
`,
  },
  {
    why: "Busca de um Command com ícone ao lado: a linha de baixo passa do campo para a caixa dos dois.",
    from: `    & > svg {
      flex-shrink: 0;
      width: 1rem;
      height: 1rem;
    }

    & [data-slot="command-input"] {
      padding-inline: 0;
      border-bottom: 0;
      color: var(--ui-foreground);
    }
  }
`,
    to: `  }

  [data-slot="command"] * > svg:has(~ [data-slot="command-input"]) {
    flex-shrink: 0;
    width: 1rem;
    height: 1rem;
  }

  [data-slot="command"]:not(._) * > svg ~ [data-slot="command-input"] {
    padding-inline: 0;
    border-bottom: 0;
    color: var(--ui-foreground);
  }
`,
  },
  {
    why: "Seletor de data: os botões por cima do fim do campo. O app não usa a peça.",
    from: "  /* The trigger and clear button right after the input sit inside the input's end. */\n",
    until: '  [data-slot="date-picker-hint"] {\n',
  },
  {
    why: "Código de uso único inválido: a borda das casas fica vermelha. O app não usa a peça.",
    from: '  [data-slot="otp-input"]:has([aria-invalid="true"])\n',
    until: '  [data-slot="otp-input-separator"] {\n',
  },
];

/** Aplica as trocas ao texto do `web.css`. */
export function narrowHas(css: string): string {
  return SWAPS.reduce((text, swap) => {
    const start = text.indexOf(swap.from);
    const end = "to" in swap ? start + swap.from.length : text.indexOf(swap.until, start);
    if (start < 0 || end < 0 || text.includes(swap.from, start + 1)) throw new Error(`O web.css do ui-sdk mudou; reveja em build/narrow-has.ts a troca: ${swap.why}`);
    return text.slice(0, start) + ("to" in swap ? swap.to : "") + text.slice(end);
  }, css);
}

export const webCssFile = () => createRequire(import.meta.url).resolve("@ui-sdk/core/web.css");

const IMPORT = '@import "@ui-sdk/core/web.css" layer(components);';

/** Põe o `web.css` já trocado no lugar do `@import` de `src/index.css`. Precisa vir antes do Tailwind, que resolve os imports. */
export function narrowUiSdk(): Plugin {
  return {
    name: "av-narrow-has",
    enforce: "pre",
    transform(code, id) {
      if (!/\/src\/index\.css(\?|$)/.test(id)) return;
      if (!code.includes(IMPORT)) throw new Error(`src/index.css precisa importar o ui-sdk com: ${IMPORT}`);
      return { code: code.replace(IMPORT, () => `@layer components {\n${narrowHas(fs.readFileSync(webCssFile(), "utf8"))}\n}`), map: null };
    },
  };
}
