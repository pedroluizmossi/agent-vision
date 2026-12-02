import { readFileSync } from "node:fs";
import { compile } from "tailwindcss";
import { expect, test } from "vitest";

test("`dark:` segue o modo do app, e o do sistema só quando o app não escolhe claro", async () => {
  const css = readFileSync("src/index.css", "utf8");
  const variant = css.match(/@custom-variant dark \{[\s\S]*?\n\}/)?.[0];
  if (!variant) throw new Error("variante dark não encontrada");
  const built = (await compile(`${variant}\n@tailwind utilities;`)).build(["dark:hidden"]);

  const media = built.indexOf("@media (prefers-color-scheme: dark)");
  const forced = built.indexOf(':where(:root[data-av-theme="dark"], :root[data-av-theme="dark"] *)');
  const system = built.indexOf(':where(:root:not([data-av-theme="light"]), :root:not([data-av-theme="light"]) *)');
  expect(forced).toBeGreaterThan(-1);
  expect(media).toBeGreaterThan(forced);
  expect(system).toBeGreaterThan(media);
  expect(built.match(/display: none/g)).toHaveLength(2);
});
