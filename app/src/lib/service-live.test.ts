import { expect, test } from "vitest";
import { EMPTY_TAIL, appendTail, parseLine } from "./service-live";

// O formato log4j com contexto, como o perfil Java entrega (`ProfileInfo.log_lines`).
const LOG4J = [/^(?<level>[A-Z]+)\s+\((?<context>[^)]*)\)\s+\[(?<thread>[^\]]*)\]\s+(?<logger>\S+)\s+-\s?(?<message>.*)$/];

const feed = (chunks: string[], patterns: RegExp[] = [], limit?: number) =>
  chunks.reduce((tail, chunk) => appendTail(tail, chunk, patterns, limit), EMPTY_TAIL);

test("com o formato do perfil, a entrada fica só com nível, logger curto e mensagem", () => {
  const line = "WARN  (user@example.com:tenant getMetadata / d3bba4bb-823b / ca67e594-d7e2) [app.thread-pool-6] com.x.ServiceRunner - silent exception: OBJECT_NOT_FOUND";
  expect(parseLine(line, LOG4J)).toEqual({ level: "warn", label: "WARN", logger: "ServiceRunner", message: "silent exception: OBJECT_NOT_FOUND" });
  expect(parseLine("INFO  (:  /  / ) [main] Server - Starting server", LOG4J)).toMatchObject({ level: "info", logger: "Server", message: "Starting server" });
});

test("sem formato conhecido, vale o nível no começo da linha", () => {
  expect(parseLine("555  [main] WARN  e.Issue  - WARNING: sem documentação")).toEqual({
    level: "warn", label: "WARN", logger: "", message: "e.Issue  - WARNING: sem documentação",
  });
  expect(parseLine("[ERROR] build falhou")).toMatchObject({ level: "error", message: "build falhou" });
  expect(parseLine("CRITICAL caiu")).toMatchObject({ level: "error", message: "caiu" });
  expect(parseLine("CRITICAL: caiu", [/^(?<level>[A-Z]+):\s+(?<message>.*)$/])).toMatchObject({ level: "error", message: "caiu" });
  expect(parseLine("rules.sd.json")).toBeNull();
  expect(parseLine("INFORMATION schema")).toBeNull();
});

test("junta linha partida entre pedaços e só entrega linha completa", () => {
  const tail = feed(["INFO  (c) [main] Ser", "ver - subiu\nWARN  (c) [main] X - at"], LOG4J);
  expect(tail.entries.map((e) => e.message)).toEqual(["subiu"]);
  expect(tail.partial).toBe("WARN  (c) [main] X - at");
  expect(appendTail(tail, "enção\n", LOG4J).entries.map((e) => [e.label, e.logger, e.message])).toEqual([
    ["INFO", "Server", "subiu"],
    ["WARN", "X", "atenção"],
  ]);
});

test("tira ANSI, mesmo partido entre pedaços, e fica com a última reescrita da linha", () => {
  const tail = feed(["\u001b[3", "1mERROR\u001b[0m falhou\r\n", "10%\r50%\r100%\n", "\u001b]777;av-prepared;abc\u0007pronto\n", "\n   \n"]);
  expect(tail.entries.map((e) => e.message)).toEqual(["falhou", "100%", "pronto"]);
  expect(tail.entries[0].level).toBe("error");
});

test("stack trace e causa se recolhem na entrada que os causou", () => {
  const log = [
    "ERROR (ctx) [t] Svc - Falha",
    "com.x.SdkClientException: sem credencial",
    "\tat com.x.A.b(A.java:1)",
    "Caused by: com.x.Outra: negado",
    "\t... 17 more",
    "INFO  (ctx) [t] Svc - segue",
    "        class com.x.Handler",
    "solta",
  ].join("\n") + "\n";
  expect(feed([log], LOG4J).entries.map((e) => [e.level, e.message, e.detail, e.extra])).toEqual([
    ["error", "Falha", "com.x.SdkClientException: sem credencial", 4],
    ["info", "segue", "class com.x.Handler", 1],
    [null, "solta", "", 0],
  ]);
});

test("guarda só o fim e numera as entradas em sequência", () => {
  const tail = feed(["a\nb\nc\n", "d\n"], [], 2);
  expect(tail.entries.map((e) => [e.n, e.message])).toEqual([[2, "c"], [3, "d"]]);
});

test("linha gigante não trava e sai cortada", () => {
  const started = performance.now();
  const tail = feed([`INFO  (c) [main] Server - ${"x=@Desc(name=\"a\"), ".repeat(2000)}\n`], LOG4J);
  expect(tail.entries[0].message.length).toBeLessThanOrEqual(600);
  expect(performance.now() - started).toBeLessThan(500);
});
