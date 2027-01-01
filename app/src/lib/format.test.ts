import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { bytes, cost, elapsed, fromNow, money, percent, perMillion, span, toolSummary } from "@/lib/format";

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

test("a unidade é escolhida depois de arredondar e preço por milhão pequeno não vira zero", async () => {
  await i18n.changeLanguage("en");
  expect(bytes(999_999)).toBe("1 MB");
  expect(bytes(999)).toBe("999 byte");
  expect(perMillion(0.0004)).toBe("$0.0004");
  expect(perMillion(3)).toBe("$3");
  expect(perMillion(0)).toBe("$0");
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
  // Uma palavra só vem sem aspas no embrulho.
  expect(toolSummary({ command: "/usr/bin/zsh -lc pwd" })).toBe("pwd");
  // Sessões do Codex e o Antigravity usam outros nomes de campo.
  expect(toolSummary({ cmd: "cargo fmt", workdir: "/p" })).toBe("cargo fmt");
  expect(toolSummary({ CommandLine: "cargo test" })).toBe("cargo test");
  expect(toolSummary({ Path: "/projeto/nota.txt" })).toBe("/projeto/nota.txt");
});

test("quanto falta conta horas e, a partir de um dia, dias de calendário", async () => {
  await i18n.changeLanguage("pt-BR");
  const now = new Date(2026, 11, 6, 13, 0).getTime();
  expect(fromNow(new Date(2026, 11, 6, 13, 20).toISOString(), now)).toBe("em 20 min.");
  expect(fromNow(new Date(2026, 11, 7, 9, 0).toISOString(), now)).toBe("em 20 h");
  expect(fromNow(new Date(now + 59 * 60_000 + 30_000).toISOString(), now)).toBe("em 1 h");
  expect(fromNow(new Date(2026, 11, 8, 9, 0).toISOString(), now)).toBe("depois de amanhã");
  expect(fromNow(new Date(2026, 11, 10, 9, 0).toISOString(), now)).toBe("em 4 dias");
  await i18n.changeLanguage("en");
});

test("resumo das mudanças do Codex com caminho do Windows mostra só o nome", () => {
  expect(toolSummary([{ path: "C:\\repo\\src\\a.rs", kind: "update" }, { path: "/r/b.ts", kind: "add" }])).toBe("a.rs, +b.ts");
});

test("duração em segundos sai na maior unidade, sem zeros, no idioma ativo", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(plain(span(0))).toBe("0 s");
  expect(plain(span(45))).toBe("45 s");
  expect(plain(span(300))).toBe("5 min");
  expect(plain(span(90))).toBe("1 min 30 s");
  expect(plain(span(9000))).toBe("2 h 30 min");
  expect(plain(span(7200))).toBe("2 h");
  expect(plain(span(3 * 86_400 + 60))).toBe("3 dias");
  await i18n.changeLanguage("en");
  expect(plain(span(300))).toBe("5 min");
  expect(plain(span(45))).toBe("45 sec");
});

test("a duração arredonda antes de escolher a unidade", async () => {
  await i18n.changeLanguage("en");
  expect(elapsed(4100)).toBe("4.1s");
  expect(elapsed(999.6)).toBe("1s");
  expect(elapsed(-5)).toBe("0ms");
});

test("a linha de uma edição em patch diz o arquivo, e não o JSON da entrada", async () => {
  expect(toolSummary({ input: "[a.txt#4877]\nPUT 1.=1:\n+linha 1" })).toBe("a.txt");
  expect(toolSummary("*** Begin Patch\n*** Update File: src/a.rs\n@@\n-x\n+y\n*** Add File: c.md\n+z\n*** End Patch")).toBe("a.rs, c.md");
  expect(toolSummary({ input: "qualquer" })).toBe('{"input":"qualquer"}');
});
