import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { bytes, cost, money, percent, toolSummary } from "@/lib/format";

const plain = (text: string | null) => text?.replace(/ /g, " ");

test("custos usam dois decimais e só abaixo de um centavo ganham mais casas", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(plain(cost(0.37))).toBe("US$ 0,37");
  expect(plain(cost(0.156))).toBe("US$ 0,16");
  expect(plain(cost(0.04))).toBe("US$ 0,04");
  expect(plain(cost(12.5))).toBe("US$ 12,50");
  expect(plain(cost(0))).toBe("US$ 0,00");
  // Um custo pequeno não vira zero.
  expect(plain(cost(0.004))).toBe("US$ 0,004");
  expect(plain(cost(0.00042))).toBe("US$ 0,0004");
  expect(plain(cost(0.007))).toBe("US$ 0,01");
  expect(cost(null)).toBeNull();
  expect(plain(money(0.004))).toBe("US$ 0,004");
  expect(plain(money(1234.5))).toBe("US$ 1.234,50");

  await i18n.changeLanguage("en");
  expect(cost(0.156)).toBe("$0.16");
  expect(cost(0.004)).toBe("$0.004");
});

test("memória e CPU seguem o idioma ativo; CPU passa de 100% com vários núcleos", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(plain(bytes(1_234_000_000))).toBe("1,2 GB");
  expect(plain(bytes(130_000_000))).toBe("130 MB");
  expect(plain(percent(2.46))).toBe("2,5%");
  expect(plain(percent(35.4))).toBe("35%");
  expect(plain(percent(150))).toBe("150%");
  expect(plain(percent(0))).toBe("0%");

  await i18n.changeLanguage("en");
  expect(bytes(1_234_000_000)).toBe("1.2 GB");
  expect(percent(2.46)).toBe("2.5%");
});

test("resumo da ferramenta: tira o embrulho do shell e lista os arquivos mudados", () => {
  expect(toolSummary({ command: `/usr/bin/zsh -lc "rg -n \\"x\\" app && ls"` })).toBe(`rg -n "x" app && ls`);
  expect(toolSummary({ command: "bash -lc 'pnpm typecheck'" })).toBe("pnpm typecheck");
  expect(toolSummary({ command: ["bash", "-lc", "cargo fmt"] })).toBe("cargo fmt");
  expect(toolSummary({ command: ["git", "status"] })).toBe("git status");
  // Comando sem embrulho, ou programa que não é shell, fica como veio.
  expect(toolSummary({ command: "cargo test -p av-core" })).toBe("cargo test -p av-core");
  expect(toolSummary({ command: `python -c "print(1)"` })).toBe(`python -c "print(1)"`);
  expect(toolSummary([
    { path: "/repo/README.md", kind: "update" },
    { path: "/repo/app/novo.ts", kind: "add" },
    { path: "/repo/velho.ts", kind: "delete" },
  ])).toBe("README.md, +novo.ts, −velho.ts");
  expect(toolSummary({ file_path: "/a.ts" })).toBe("/a.ts");
});
