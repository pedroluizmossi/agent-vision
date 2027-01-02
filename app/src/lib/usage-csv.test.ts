import { expect, test } from "vitest";
import type { Project, UsageRow } from "@/api";
import i18n from "@/lib/i18n";
import { NO_PROJECT } from "@/lib/usage";
import { CSV_BOM, csvCell, csvFileName, csvNumber, dailyCsv, defaultCsvSeparator, detailedCsv, toCsv } from "@/lib/usage-csv";
import { usageRowDefaults } from "@/test/fixtures";

const projects: Project[] = [{ id: "a", name: "app", path: "/p/app", created_at: "" }];

const row = (day: string, cwd: string, cost: number, extra: Partial<UsageRow> = {}): UsageRow => ({ ...usageRowDefaults,
  day, agent: "claude_code", model: "opus", cwd, tasks: 1, failed: 0, cost_usd: cost, duration_s: 1800, ...extra,
});

test("separador segue o idioma", () => {
  expect(defaultCsvSeparator("pt-BR")).toBe("semicolon");
  expect(defaultCsvSeparator("en")).toBe("comma");
  expect(defaultCsvSeparator(undefined)).toBe("comma");
});

test("números sem moeda, com decimal do separador e sem ruído de ponto flutuante", () => {
  expect(csvNumber(0.1 + 0.2, "comma")).toBe("0.3");
  expect(csvNumber(1234.5, "semicolon")).toBe("1234,5");
  expect(csvNumber(-0.0000001, "comma")).toBe("0");
});

test("escapa aspas, separador e quebra de linha segundo a RFC 4180", () => {
  expect(csvCell('diz "oi"', "comma")).toBe('"diz ""oi"""');
  expect(csvCell("a;b", "semicolon")).toBe('"a;b"');
  expect(csvCell("a;b", "comma")).toBe("a;b");
  expect(csvCell("a,b", "comma")).toBe('"a,b"');
  expect(csvCell("linha\nnova", "comma")).toBe('"linha\nnova"');
  expect(csvCell(2.5, "semicolon")).toBe("2,5");
  expect(toCsv([["a", 1.5], ["b", 2]], "semicolon")).toBe(`${CSV_BOM}a;1,5\r\nb;2\r\n`);
});

test("o texto que a planilha leria como fórmula sai marcado como texto, e o número não", () => {
  expect(csvCell("=HYPERLINK(\"http://x\")", "comma")).toBe(`"'=HYPERLINK(""http://x"")"`);
  for (const text of ["+1", "-item", "@soma", " =1+1", "\tx"]) expect(csvCell(text, "comma")).toBe(`'${text}`);
  expect(csvCell(-2.5, "semicolon")).toBe("-2,5");
  expect(csvCell("a = b", "comma")).toBe("a = b");
});

test("por dia soma dia × grupo dentro do período e traduz grupos especiais", () => {
  const rows = [
    row("2026-11-24", "/p/app", 2),
    row("2026-11-24", "/p/app", 0.5, { agent: "codex", failed: 1 }),
    row("2026-11-23", "/tmp/x", 1),
    row("2026-10-01", "/p/app", 100),
  ];
  const csv = dailyCsv(rows, {
    projects, group: "project", period: 7, today: new Date(2026, 10, 24), separator: "semicolon",
    headers: { day: "Dia", group: "Projeto", tasks: "Tarefas", failed: "Falhas", cost: "Custo (US$)", hours: "Horas" },
    label: (key, text) => (key === NO_PROJECT ? "Fora; de projetos" : text),
  });
  expect(csv).toBe(
    `${CSV_BOM}Dia;Projeto;Tarefas;Falhas;Custo (US$);Horas\r\n` +
      `2026-11-23;"Fora; de projetos";1;0;1;0,5\r\n` +
      `2026-11-24;app;2;1;2,5;1\r\n`,
  );
});

test("por dia conta uma vez a tarefa que usou dois modelos no dia", () => {
  const twice = { failed: 1, subjects: { counted: ["a"], failed: ["a"], cancelled: [] } };
  const csv = dailyCsv([
    row("2026-11-23", "/p/app", 1, { model: "opus", ...twice }),
    row("2026-11-23", "/p/app", 1, { model: "haiku", ...twice }),
    row("2026-11-24", "/p/app", 1, { model: "haiku", ...twice }),
  ], {
    projects, group: "project", period: 7, today: new Date(2026, 10, 24), separator: "comma",
    headers: { day: "d", group: "g", tasks: "t", failed: "f", cost: "c", hours: "h" }, label: (_key, text) => text,
  });
  expect(csv.split("\r\n").slice(1, 3)).toEqual(["2026-11-23,app,1,1,2,1", "2026-11-24,app,1,1,1,0.5"]);
});

test("detalhado traz as linhas cruas com o projeto ao lado da pasta", () => {
  const csv = detailedCsv([row("2026-11-24", "/p/app/src", 1.25, { tokens_in: 900, tokens_out: 40, api_equivalent_usd: 2.5, estimated_usd: 0.25 }), row("2026-11-24", "/tmp/x", 0, { model: null })], projects, "comma");
  expect(csv.split("\r\n")).toEqual([
    `${CSV_BOM}day,agent,model,project,cwd,tasks,failed,cost_usd,duration_s,tokens_in,tokens_out,source,provider,api_equivalent_usd,estimated_usd`,
    "2026-11-24,claude_code,opus,app,/p/app/src,1,0,1.25,1800,900,40,task,,2.5,0.25",
    "2026-11-24,claude_code,,,/tmp/x,1,0,0,1800,0,0,task,,0,0",
    "",
  ]);
});


test("nome do arquivo leva a data local e segue o idioma", async () => {
  await i18n.changeLanguage("pt-BR");
  expect(csvFileName(new Date(2026, 0, 5))).toBe("agent-vision-uso-2026-01-05.csv");
  await i18n.changeLanguage("en");
  expect(csvFileName(new Date(2026, 0, 5))).toBe("agent-vision-usage-2026-01-05.csv");
});
