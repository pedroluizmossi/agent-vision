import { afterEach, expect, test, vi } from "vitest";
import type { ProfileInfo } from "@/api";
import { findFrames } from "./stack-trace";
import { HEAD, IDLE_MS, LogFormatter, formatLine, logPatterns, stripAnsi, type LogPatterns } from "./log-format";

// Os mesmos textos do perfil Java do daemon (`crates/core/src/service_profiles/java.rs`, `LOG_LINES`);
// um teste do core confere que este arquivo os contém.
const LOG4J_CONTEXT = String.raw`^(?<level>TRACE|DEBUG|INFO|NOTICE|WARN(?:ING)?|ERROR|SEVERE|FATAL|CONFIG|FINE(?:R|ST)?)\s+(?:(?<context>\([^()]*\))\s+)?(?<thread>\[[^\]]*\])\s+(?<logger>[^\s\[\]()]+)\s+-\s?(?<message>.*)$`;
const TTCC = String.raw`^(?<time>(?:\d{4}-\d{2}-\d{2}[T ])?\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?|\d+)\s+(?<thread>\[[^\]]*\])\s+(?<level>TRACE|DEBUG|INFO|NOTICE|WARN(?:ING)?|ERROR|SEVERE|FATAL|CONFIG|FINE(?:R|ST)?)\s+(?<logger>[^\s\[\]]+)\s+-\s?(?<message>.*)$`;
const SPRING_BOOT = String.raw`^(?<time>\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?(?:Z|[+-]\d{2}:?\d{2})?)\s+(?<level>TRACE|DEBUG|INFO|NOTICE|WARN(?:ING)?|ERROR|SEVERE|FATAL|CONFIG|FINE(?:R|ST)?)\s+(?<pid>\d+)\s+---\s+(?:\[[^\]]*\]\s+)?(?<thread>\[[^\]]*\])(?:\s+\[[^\]]*\])?\s+(?<logger>[^\s\[\]]+)\s*:\s?(?<message>.*)$`;
const LINES = [LOG4J_CONTEXT, TTCC, SPRING_BOOT];
const FRAME = String.raw`\bat\s+(?:[\w.$-]+(?:@[\w.-]+)?/{1,2})?(?<symbol>[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\.[\w$<>-]+\((?<file>[\w$-]+\.(?:java|kt|groovy|scala))(?::(?<line>\d+))?\)`;

const PROFILES: ProfileInfo[] = [
  { id: "java-spring", label: "Spring", stack_frame: { pattern: FRAME, library: ["java.", "org.springframework."] }, log_lines: LINES },
  { id: "java", label: "Java", stack_frame: null, log_lines: LINES },
];
const patterns = logPatterns(PROFILES);
const NORMAL = { color: true, compact: false };
const COMPACT = { color: true, compact: true };

const E = "\x1b[";
const R = "\x1b[0m";
const sgr = (code: string, text: string) => `${E}${code}m${text}${R}`;

/** Formata várias linhas em sequência, com o estado passando de uma para a outra. */
function format(text: string, options = NORMAL, using: LogPatterns = patterns) {
  const state = {};
  return text.split("\n").map((line) => formatLine(line, using, options, state)).join("\n");
}

afterEach(() => {
  vi.useRealTimers();
});

const SAMPLE = [
  "INFO  (:  /  / ) [main] Server - Starting server",
  "WARN  (: getMetadata / d3bba4bb-823b-43ab-a3bf-da4b90474851 / ca67e594-d7e2-4d0d-b697-be08aa1495ad) [app.thread-pool-6] ServiceRunner - The service execution threw the silent exception: OBJECT_NOT_FOUND",
  "INFO  (user@example.com:tenant updateUser / 51a9345b-ab56-442d-a79b-715916d8018a / 91998478-3374-448e-9cd1-13568a395858) [app.shared-instance-thread-pool-2] MessageConsumer - Handling message",
  "ERROR (user@example.com:tenant updateUser / 51a9345b-ab56-442d-a79b-715916d8018a / 91998478-3374-448e-9cd1-13568a395858) [app.thread-pool-2] LambdaInvocationService - Falha de comunicação",
  "com.example.SdkClientException: Unable to load credentials",
  "        at com.example.Builder.build(SdkClientException.java:130)",
  "        at java.base/java.lang.Thread.run(Thread.java:840)",
  "        ... 17 more",
  "Caused by: com.example.ServiceException: Acesso negado",
  "        class com.example.handler.ListDomainsHandler",
  "0    [main] INFO  uilder.standalone.StandaloneBuilder  - Setting encoding.",
  "555  [main] WARN  e.IIssueHandler$DefaultIssueHandler  - WARNING:Missing documentation for element (file:/x/y.sdl line : 6 column : 9)",
  "2024-01-01T10:00:00.000Z  INFO 1234 --- [main] c.e.App : mensagem",
].join("\n");

test("formato log4j com contexto: nível, contexto, thread e logger com SGR padrão", () => {
  const [info, warn] = format(SAMPLE).split("\n");
  expect(info).toBe(
    `${sgr("32", "INFO")}  ${sgr("2", "(:  /  / )")} ${sgr("2", "[main]")} ${sgr("36", "Server")} - Starting server`,
  );
  expect(warn.startsWith(`${sgr("1;33", "WARN")}  ${E}2m(: getMetadata /`)).toBe(true);
  expect(warn).toContain(`${sgr("2", "[app.thread-pool-6]")} ${sgr("36", "ServiceRunner")} - The service execution`);
});

test("linha de ERROR: nível e mensagem em vermelho; as continuações herdam o nível", () => {
  const lines = format(SAMPLE).split("\n");
  expect(lines[3]).toMatch(new RegExp(`^${escape(sgr("1;31", "ERROR"))} `));
  expect(lines[3].endsWith(` - ${sgr("31", "Falha de comunicação")}`)).toBe(true);
  // Exceção e Caused by em destaque, frame do projeto na cor normal, de biblioteca e "... more" apagados.
  expect(lines[4]).toBe(sgr("1;31", "com.example.SdkClientException: Unable to load credentials"));
  expect(lines[5]).toBe("        at com.example.Builder.build(SdkClientException.java:130)");
  expect(lines[6]).toBe(sgr("2", "        at java.base/java.lang.Thread.run(Thread.java:840)"));
  expect(lines[7]).toBe(sgr("2", "        ... 17 more"));
  expect(lines[8]).toBe(sgr("1;31", "Caused by: com.example.ServiceException: Acesso negado"));
  expect(lines[9]).toBe(sgr("31", "        class com.example.handler.ListDomainsHandler"));
});

test("segundo formato (ms [thread] NÍVEL logger) e o padrão do Spring Boot", () => {
  const lines = format(SAMPLE).split("\n");
  expect(lines[10]).toBe(
    `${sgr("2", "0")}    ${sgr("2", "[main]")} ${sgr("32", "INFO")}  ${sgr("36", "uilder.standalone.StandaloneBuilder")}  - Setting encoding.`,
  );
  expect(lines[11]).toContain(`${sgr("1;33", "WARN")}  ${sgr("36", "e.IIssueHandler$DefaultIssueHandler")}  - WARNING:Missing`);
  expect(lines[12]).toBe(
    `${sgr("2", "2024-01-01T10:00:00.000Z")}  ${sgr("32", "INFO")} ${sgr("2", "1234")} --- ${sgr("2", "[main]")} ${sgr("36", "c.e.App")} : mensagem`,
  );
  // Spring Boot 3.2+, com o nome da aplicação antes da thread.
  const named = format("2024-01-01T10:00:00.000+00:00 ERROR 1234 --- [loja] [           main] c.e.App      : falhou");
  expect(named).toContain(`${sgr("2", "[           main]")} ${sgr("36", "c.e.App")}      : ${sgr("31", "falhou")}`);
  // Com rastreamento, o identificador vem depois da thread.
  const traced = format("2024-01-01T10:00:00.000Z  INFO 1234 --- [loja] [nio-8080-exec-1] [803b448a-3425f23b] c.e.App : oi");
  expect(traced).toContain(`${sgr("2", "[nio-8080-exec-1]")} [803b448a-3425f23b] ${sgr("36", "c.e.App")} : oi`);
});

test("sem o modo compacto, o texto visível fica idêntico ao original", () => {
  expect(stripAnsi(format(SAMPLE))).toBe(SAMPLE);
  expect(format(SAMPLE)).not.toBe(SAMPLE);
});

test("linha que já tem ANSI fica intacta, mas o nível dela vale para as continuações", () => {
  const colored = `2024-01-01T10:00:00.000Z ${E}31mERROR${R} 1234 --- [main] c.e.App : falhou`;
  const out = format([colored, "\tat java.lang.Thread.run(Thread.java:1)", "\tat com.example.Loja.rodar(Loja.java:9)"].join("\n")).split("\n");
  expect(out[0]).toBe(colored);
  expect(out[1]).toBe(sgr("2", "\tat java.lang.Thread.run(Thread.java:1)"));
  expect(out[2]).toBe("\tat com.example.Loja.rodar(Loja.java:9)");
  // Saída que não é log (barra de progresso com \r, limpeza de tela) passa sem mudança.
  expect(format("INFO baixando\r50%\r100%")).toBe("INFO baixando\r50%\r100%");
  expect(format(`${E}2J${E}HINFO  [main] A - b`)).toBe(`${E}2J${E}HINFO  [main] A - b`);
});

test("reconhecimento genérico do nível para logs de outras linguagens", () => {
  expect(format("[ERROR] Failed to execute goal", NORMAL, logPatterns([]))).toBe(`${sgr("1;31", "[ERROR]")}${sgr("31", " Failed to execute goal")}`);
  expect(format("2024-01-01 10:00:00,123 WARNING mod: algo", NORMAL, logPatterns([]))).toBe(
    `${sgr("2", "2024-01-01 10:00:00,123 ")}${sgr("1;33", "WARNING")} mod: algo`,
  );
  expect(format("CRITICAL caiu", NORMAL, logPatterns([]))).toBe(`${sgr("1;31", "CRITICAL")}${sgr("31", " caiu")}`);
  // Texto qualquer, sem nível antes, não muda.
  expect(format("Compilando 12 arquivos", NORMAL, logPatterns([]))).toBe("Compilando 12 arquivos");
});

test("modo compacto: thread fora, contexto vazio fora e UUIDs com 8 caracteres", () => {
  const lines = stripAnsi(format(SAMPLE, COMPACT)).split("\n");
  expect(lines[0]).toBe("INFO  Server - Starting server");
  expect(lines[1]).toBe("WARN  (: getMetadata / d3bba4bb / ca67e594) ServiceRunner - The service execution threw the silent exception: OBJECT_NOT_FOUND");
  expect(lines[3]).toBe("ERROR (user@example.com:tenant updateUser / 51a9345b / 91998478) LambdaInvocationService - Falha de comunicação");
  expect(lines[10]).toBe("0    INFO  uilder.standalone.StandaloneBuilder  - Setting encoding.");
  expect(lines[12]).toBe("2024-01-01T10:00:00.000Z  INFO 1234 --- c.e.App : mensagem");
  // Mensagem e stack trace inteiros.
  expect(lines.slice(4, 10)).toEqual(SAMPLE.split("\n").slice(4, 10));
  // Sem cor, só a forma compacta.
  expect(format(SAMPLE, { color: false, compact: true })).toBe(lines.join("\n"));
});

test("no modo compacto, os links de stack trace caem no texto exibido", () => {
  const shown = stripAnsi(format(SAMPLE, COMPACT)).split("\n");
  const [frame] = findFrames(shown[5], patterns.frames);
  expect(shown[5].slice(frame.start, frame.end)).toBe("at com.example.Builder.build(SdkClientException.java:130)");
});

test("linha partida entre pedaços e caractere UTF-8 cortado no meio", () => {
  const out: string[] = [];
  const formatter = new LogFormatter((text) => out.push(text), { ...NORMAL, patterns: () => patterns });
  const bytes = new TextEncoder().encode("ERROR (:  /  / ) [main] Loja - Falha de comunicação\r\n");
  const cut = bytes.indexOf(0xa7); // segundo byte do "ç"
  formatter.write(bytes.slice(0, 10));
  formatter.write(bytes.slice(10, cut));
  expect(out).toEqual([]);
  formatter.write(bytes.slice(cut));
  expect(out).toEqual([
    `${sgr("1;31", "ERROR")} ${sgr("2", "(:  /  / )")} ${sgr("2", "[main]")} ${sgr("36", "Loja")} - ${sgr("31", "Falha de comunicação")}\r\n`,
  ]);
  formatter.dispose();
});

test("linha incompleta sai como está depois do tempo limite, e o resto dela também", () => {
  vi.useFakeTimers();
  const out: string[] = [];
  const formatter = new LogFormatter((text) => out.push(text), { ...NORMAL, patterns: () => patterns });
  formatter.write("Senha: ");
  expect(out).toEqual([]);
  vi.advanceTimersByTime(IDLE_MS);
  expect(out).toEqual(["Senha: "]);
  formatter.write("ERROR fim\r\nINFO  [main] A - b\r\n");
  expect(out[1]).toBe(`ERROR fim\r\n${sgr("32", "INFO")}  ${sgr("2", "[main]")} ${sgr("36", "A")} - b\r\n`);
  // Linha completa a tempo não dispara o timer.
  formatter.write("INFO  [main] A - ");
  formatter.write("c\n");
  vi.advanceTimersByTime(IDLE_MS * 2);
  expect(out).toHaveLength(3);
  // O fim do fluxo entrega o que estiver esperando.
  formatter.write("sem fim");
  formatter.flush();
  expect(out[3]).toBe("sem fim");
  formatter.dispose();
});

test("o tempo limite conta da linha atual, e não de um pedaço de uma linha anterior", () => {
  vi.useFakeTimers();
  const out: string[] = [];
  const formatter = new LogFormatter((text) => out.push(text), { ...NORMAL, patterns: () => patterns });
  formatter.write("primeira li");
  vi.advanceTimersByTime(IDLE_MS - 10);
  // A linha se completa e a seguinte começa no mesmo pedaço: ela tem o tempo inteiro para terminar.
  formatter.write("nha\nINFO  [main] A - ");
  vi.advanceTimersByTime(20);
  formatter.write("b\n");
  expect(out).toEqual(["primeira linha\n", `${sgr("32", "INFO")}  ${sgr("2", "[main]")} ${sgr("36", "A")} - b\n`]);
  formatter.dispose();
});

test("reset recomeça o fluxo: descarta o pedaço pendente e o nível herdado", () => {
  const out: string[] = [];
  const formatter = new LogFormatter((text) => out.push(text), { ...NORMAL, patterns: () => patterns });
  formatter.write("ERROR (:  /  / ) [main] A - b\n");
  formatter.write("meio de li");
  formatter.reset();
  formatter.write("\tat java.lang.Thread.run(Thread.java:1)\n");
  expect(out[1]).toBe("\tat java.lang.Thread.run(Thread.java:1)\n");
  formatter.dispose();
});

test("linha gigante não trava: só o começo passa pelas regex, e o modo compacto ainda vale", () => {
  const message = "x".repeat(60_000);
  const line = `ERROR (user@example.com:tenant updateUser / 51a9345b-ab56-442d-a79b-715916d8018a / 91998478-3374-448e-9cd1-13568a395858) [app.thread-pool-2] Servico - ${message}`;
  const started = performance.now();
  const normal = format(line);
  const compact = format(line, COMPACT);
  // Também um começo que faria as regex trabalharem muito, sem fim de grupo à vista.
  format(`INFO  (${"( ".repeat(40_000)}`);
  format(`2024-01-01T10:00:00.000Z  INFO 1 --- ${"[".repeat(50_000)}`);
  expect(performance.now() - started).toBeLessThan(500);
  expect(stripAnsi(normal)).toBe(line);
  expect(normal.startsWith(sgr("1;31", "ERROR"))).toBe(true);
  expect(stripAnsi(compact)).toBe(`ERROR (user@example.com:tenant updateUser / 51a9345b / 91998478) Servico - ${message}`);
  expect(line.length).toBeGreaterThan(HEAD * 10);
});

test("padrões vindos do daemon: inválidos ou grandes demais ficam de fora, sem quebrar", () => {
  const broken = logPatterns([
    { id: "quebrado", label: "x", stack_frame: { pattern: "(", library: [] }, log_lines: ["(", `^(?<level>INFO)${"x?".repeat(600)}`, "^(?<level>ERROR) (?<message>.*)$"] },
  ]);
  expect(broken.lines.map((r) => r.source)).toEqual(["^(?<level>ERROR) (?<message>.*)$"]);
  expect(broken.frames).toEqual([]);
  expect(format("ERROR caiu", NORMAL, broken)).toBe(`${sgr("1;31", "ERROR")} ${sgr("31", "caiu")}`);
});

test("com o perfil conhecido, só os padrões dele; senão, os de todos sem repetir", () => {
  const own = { id: "outro", label: "x", stack_frame: null, log_lines: ["^(?<level>INFO): (?<message>.*)$"] };
  expect(logPatterns([...PROFILES, own], "outro").lines).toHaveLength(1);
  expect(logPatterns([...PROFILES, own]).lines).toHaveLength(4);
  expect(logPatterns([...PROFILES, own], "desconhecido").lines).toHaveLength(4);
});

function escape(text: string) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
