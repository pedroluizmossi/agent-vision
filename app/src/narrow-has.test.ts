// As trocas de `build/narrow-has.ts` no CSS do ui-sdk, e que ninguém traga de volta uma regra que recalcula a página inteira.
import fs from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";
import { narrowHas, UNUSED, webCssFile } from "../build/narrow-has.ts";

const packaged = fs.readFileSync(webCssFile(), "utf8");
const src = path.resolve(import.meta.dirname);

/** Os seletores de um CSS com regras aninhadas, com o `&` trocado pelo seletor de fora. */
function selectors(css: string): string[] {
  const found: string[] = [];
  const around: string[] = [];
  let text = "";
  for (const char of css.replace(/\/\*[\s\S]*?\*\//g, "")) {
    if (char === "{") {
      const own = text.trim().replace(/\s+/g, " ");
      const outer = around.at(-1) ?? "";
      const full = own.startsWith("@") || !outer ? (own.startsWith("@") ? outer : own) : own.includes("&") ? own.replaceAll("&", () => `:is(${outer})`) : `${outer} ${own}`;
      if (!own.startsWith("@")) found.push(full);
      around.push(full);
      text = "";
    } else if (char === "}") {
      around.pop();
      text = "";
    } else if (char === ";") text = "";
    else text += char;
  }
  return found;
}

/** Corta em `at` só fora de parênteses e colchetes. */
function split(selector: string, at: RegExp): string[] {
  const parts = [""];
  let depth = 0;
  for (const char of selector) {
    if ("([".includes(char)) depth += 1;
    if (")]".includes(char)) depth -= 1;
    if (depth === 0 && at.test(char)) parts.push("");
    else parts[parts.length - 1] += char;
  }
  return parts.map((part) => part.trim()).filter(Boolean);
}

/** Abre em vários o seletor que é só um `:is(…)`. */
function bare(selector: string): string[] {
  if (!selector.startsWith(":is(")) return [selector];
  let depth = 0;
  const end = [...selector].findIndex((char) => {
    if (char === "(") depth += 1;
    if (char === ")") depth -= 1;
    return char === ")" && depth === 0;
  });
  return end === selector.length - 1 ? split(selector.slice(4, -1), /,/).flatMap(bare) : [selector];
}

/**
 * Regras com um `:has()` antes do alvo, e o alvo reconhecido só por `[data-slot]` ou pela tag: cada elemento que entra na página
 * invalida todos os que têm esse atributo ou essa tag. Com uma classe ou um id no alvo, só os que os têm.
 */
function wide(css: string): string[] {
  return selectors(css).flatMap((list) => split(list, /,/)).flatMap(bare).filter((selector) => {
    const parts = split(selector, /[\s>+~]/);
    const target = parts.at(-1)!;
    return parts.slice(0, -1).some((part) => part.includes(":has(")) && !/[.#][\w-]/.test(target) && /^[a-z]|data-slot|:is\(/.test(target);
  });
}

test("as trocas valem para o ui-sdk instalado e não sobra regra que recalcula a página inteira", () => {
  expect(wide(packaged).length).toBeGreaterThan(0);
  expect(wide(narrowHas(packaged))).toEqual([]);
});

test("um pacote que mudou um trecho trocado é erro, e não uma troca que deixou de valer", () => {
  expect(() => narrowHas(packaged.replace("so a long label wraps", "so long labels wrap"))).toThrow("reveja em build/narrow-has.ts");
});

test("o CSS do app não tem regra que recalcula a página inteira", () => {
  expect(wide(fs.readFileSync(path.join(src, "index.css"), "utf8"))).toEqual([]);
});

test("o app não usa as peças que ficaram sem as regras delas", () => {
  const files = fs.readdirSync(src, { recursive: true, encoding: "utf8" }).filter((file) => /\.tsx?$/.test(file) && !file.includes("narrow-has"));
  const using = files.filter((file) => UNUSED.some((part) => new RegExp(`@ui-sdk/[\\w-]+/${part}|data-slot="${part}`).test(fs.readFileSync(path.join(src, file), "utf8"))));
  expect(using).toEqual([]);
});
