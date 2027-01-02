import type { Project, UsageRow } from "@/api";
import { rowCost, type CostDisplay } from "@/lib/cost";
import i18n from "@/lib/i18n";
import { saveBlob } from "@/lib/image-actions";
import { groupKey, periodDays, usageCounter, withoutModelUse, type UsageGroup } from "@/lib/usage";

/** Vírgula com ponto decimal (padrão em inglês) ou ponto e vírgula com vírgula decimal (Excel em pt-BR). */
export const CSV_SEPARATORS = ["comma", "semicolon"] as const;
export type CsvSeparator = (typeof CSV_SEPARATORS)[number];

/** BOM UTF-8: sem ele o Excel abre o arquivo como Latin-1 e estraga os acentos. */
export const CSV_BOM = "﻿";

const FORMAT: Record<CsvSeparator, { sep: string; decimal: string }> = {
  comma: { sep: ",", decimal: "." },
  semicolon: { sep: ";", decimal: "," },
};

export function defaultCsvSeparator(language: string | undefined): CsvSeparator {
  return language?.toLowerCase().startsWith("pt") ? "semicolon" : "comma";
}

/** Número cru (sem moeda nem milhar), com até 6 casas para não levar o ruído do ponto flutuante. */
export function csvNumber(value: number, separator: CsvSeparator): string {
  const rounded = Number(value.toFixed(6));
  return String(Object.is(rounded, -0) ? 0 : rounded).replace(".", FORMAT[separator].decimal);
}

/** Texto que a planilha leria como fórmula: um pedido que é uma lista, um título com `=`. A mesma regra de `csv_text`, no core. */
const FORMULA = /^ *[=+\-@\t\r\n]/;

/**
 * Célula segundo a RFC 4180: entre aspas quando tem separador, aspas ou quebra de linha. O texto que a planilha
 * calcularia sai com o apóstrofo, que diz que é texto.
 */
export function csvCell(value: string | number, separator: CsvSeparator): string {
  const text = typeof value === "number" ? csvNumber(value, separator) : FORMULA.test(value) ? `'${value}` : value;
  return /["\r\n]/.test(text) || text.includes(FORMAT[separator].sep) ? `"${text.replace(/"/g, '""')}"` : text;
}

/** Linhas com CRLF, como pede a RFC 4180, já com o BOM. */
export function toCsv(rows: (string | number)[][], separator: CsvSeparator): string {
  return CSV_BOM + rows.map((row) => row.map((v) => csvCell(v, separator)).join(FORMAT[separator].sep)).join("\r\n") + "\r\n";
}

export interface DailyCsvOptions {
  projects: Project[];
  group: UsageGroup;
  period: number;
  today: Date;
  separator: CsvSeparator;
  headers: { day: string; group: string; tasks: string; failed: string; cost: string; hours: string };
  /** Nome visível de um grupo (traduz as chaves especiais, como "fora de projetos"). */
  label: (key: string, label: string) => string;
  /** O custo segue o custo mostrado; sem ele, gasto + equivalente em API. */
  costMode?: CostDisplay;
}

/** Uma linha por dia × grupo com uso no período, em ordem de dia e de nome. */
export function dailyCsv(rows: UsageRow[], options: DailyCsvOptions): string {
  const { projects, group, headers, label } = options;
  const days = new Set(periodDays(options.period, options.today));
  const totals = new Map<string, { day: string; group: string; tasks: number; failed: number; cost: number; duration: number; counter: ReturnType<typeof usageCounter> }>();
  for (const row of rows) {
    if (!days.has(row.day) || (group === "model" && withoutModelUse(row))) continue;
    const [key, text] = groupKey(row, group, projects);
    const id = `${row.day}\u0000${key}`;
    const entry = totals.get(id) ?? { day: row.day, group: label(key, text), tasks: 0, failed: 0, cost: 0, duration: 0, counter: usageCounter() };
    const counts = entry.counter(row);
    entry.tasks += counts.tasks;
    entry.failed += counts.failed;
    entry.cost += rowCost(row, options.costMode ?? "equivalent");
    entry.duration += row.duration_s;
    totals.set(id, entry);
  }
  const lines = [...totals.values()]
    .sort((a, b) => a.day.localeCompare(b.day) || a.group.localeCompare(b.group))
    .map((e) => [e.day, e.group, e.tasks, e.failed, e.cost, e.duration / 3600]);
  return toCsv([[headers.day, headers.group, headers.tasks, headers.failed, headers.cost, headers.hours], ...lines], options.separator);
}

/** As linhas do daemon como vieram, com o nome do projeto ao lado da pasta. */
export function detailedCsv(rows: UsageRow[], projects: Project[], separator: CsvSeparator): string {
  const header = ["day", "agent", "model", "project", "cwd", "tasks", "failed", "cost_usd", "duration_s", "tokens_in", "tokens_out", "source", "provider", "api_equivalent_usd", "estimated_usd"];
  const lines = rows.map((r) => [
    r.day, r.agent ?? "", r.model ?? "", groupKey(r, "project", projects)[1], r.cwd, r.tasks, r.failed, r.cost_usd, r.duration_s,
    r.tokens_in ?? 0, r.tokens_out ?? 0, r.source ?? "task", r.provider ?? "", r.api_equivalent_usd ?? 0, r.estimated_usd ?? 0,
  ]);
  return toCsv([header, ...lines], separator);
}

/** Baixa um CSV. O `text()` da resposta do daemon tira o BOM, e sem ele o Excel troca os acentos: volta aqui. */
export const saveCsv = (csv: string, filename: string) =>
  saveBlob(new Blob([csv.startsWith(CSV_BOM) ? csv : CSV_BOM + csv], { type: "text/csv;charset=utf-8" }), filename);

export function csvFileName(today: Date): string {
  const day = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  return `agent-vision-${i18n.t("usage.csv.file")}-${day}.csv`;
}
