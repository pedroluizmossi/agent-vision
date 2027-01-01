import fs from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";

const css = fs.readFileSync(path.join(import.meta.dirname, "index.css"), "utf8");

test("os painéis redimensionáveis cortam sem poder rolar: um salto na conversa não sobe a tela inteira", () => {
  const rule = css.match(/:is\(\[data-slot="resizable"\], \[data-slot="resizable-panel"\]\) \{([^}]*)\}/)?.[1];
  expect(rule).toMatch(/overflow:\s*clip;/);
});
