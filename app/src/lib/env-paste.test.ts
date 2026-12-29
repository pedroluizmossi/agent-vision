import { expect, test } from "vitest";
import { looksLikeEnvList, parseEnvList } from "./env-paste";

const JDBC = "jdbc:sqlserver://h:1433;databaseName=x;encrypt=true";

test("lista do IntelliJ separada por ; sem partir a URL JDBC", () => {
  const { vars, invalid } = parseEnvList(` DB_URL=${JDBC};DB_USER = sa ;TOKEN=a=b==;VAZIO=;export PORTA=8080; `);
  expect(vars).toEqual([
    ["DB_URL", JDBC],
    ["DB_USER", "sa"],
    ["TOKEN", "a=b=="],
    ["VAZIO", ""],
    ["PORTA", "8080"],
  ]);
  expect(invalid).toEqual([]);
});

test("nome repetido: o último vence, na posição da primeira aparição", () => {
  expect(parseEnvList("A=1;B=2;A=3").vars).toEqual([["A", "3"], ["B", "2"]]);
});

test("com quebras de linha, só elas separam e o ; fica no valor", () => {
  const text = `# comentário\nexport DB_URL=${JDBC};\nLISTA=a;B=c\r\n\nX=1\n`;
  expect(parseEnvList(text).vars).toEqual([
    ["DB_URL", JDBC],
    ["LISTA", "a;B=c"],
    ["X", "1"],
  ]);
});

test("as aspas em volta do valor inteiro saem; as de dentro ficam", () => {
  expect(parseEnvList(`URL="http://x:1"\nNOME='a b'\nJSON={"a":1}\nSOLTA="x\nVAZIO=""`).vars).toEqual([
    ["URL", "http://x:1"], ["NOME", "a b"], ["JSON", '{"a":1}'], ["SOLTA", '"x'], ["VAZIO", ""],
  ]);
});

test("nomes inválidos e trechos sem = são listados e não entram", () => {
  const { vars, invalid } = parseEnvList("1A=x\nSEM_IGUAL\nA-B=2\nOK=1");
  expect(vars).toEqual([["OK", "1"]]);
  expect(invalid).toEqual(["1A", "SEM_IGUAL", "A-B"]);
});

test("; seguido de nome em minúsculas não separa", () => {
  expect(parseEnvList("A=x;b=y").vars).toEqual([["A", "x;b=y"]]);
});

test("reconhece quando um texto colado é uma lista", () => {
  expect(looksLikeEnvList("A=1;B=2")).toBe(true);
  expect(looksLikeEnvList("JAVA_HOME")).toBe(false);
  expect(looksLikeEnvList("1=2")).toBe(false);
});
