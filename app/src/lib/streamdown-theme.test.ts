import { readFileSync } from "node:fs";
import { compile } from "tailwindcss";
import { expect, test } from "vitest";

// Uma cor que o tema não define não vira classe: a tela cheia da tabela ficava sem fundo, por cima da conversa.
test("o tema define as cores que o Streamdown usa nas próprias classes", async () => {
  const css = readFileSync("src/index.css", "utf8");
  const theme = css.match(/@theme inline \{[\s\S]*?\n\}/)?.[0];
  if (!theme) throw new Error("tema não encontrado");
  const names = ["bg-background", "bg-sidebar", "bg-muted", "border-border", "text-foreground", "text-muted-foreground"];
  const built = (await compile(`${theme}\n@tailwind utilities;`)).build(names);
  expect(names.filter((name) => !built.includes(`.${name} {`))).toEqual([]);
});
