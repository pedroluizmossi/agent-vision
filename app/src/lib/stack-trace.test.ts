import { expect, test } from "vitest";
import { findFrames, framePatterns } from "./stack-trace";

// O mesmo padrão que o perfil Java/Spring do daemon devolve (`crates/core/src/service_profiles/spring.rs`).
const JAVA = String.raw`\bat\s+(?:[\w.$-]+(?:@[\w.-]+)?/{1,2})?(?<symbol>[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\.[\w$<>-]+\((?<file>[\w$-]+\.(?:java|kt|groovy|scala))(?::(?<line>\d+))?\)`;
const patterns = framePatterns([
  { id: "java-spring", label: "Java", stack_frame: { pattern: JAVA, library: [] }, log_lines: [] },
  { id: "sem-padrao", label: "x", stack_frame: null, log_lines: [] },
  { id: "quebrado", label: "x", stack_frame: { pattern: "(", library: [] }, log_lines: [] },
]);

test("padrões: perfis sem padrão ou com padrão inválido ficam de fora", () => {
  expect(patterns.map((p) => p.profile)).toEqual(["java-spring"]);
});

test("acha classe, arquivo e linha das linhas de stack trace", () => {
  const line = "\tat com.loja.pedidos.PedidoService.salvar(PedidoService.java:42)";
  expect(findFrames(line, patterns)).toEqual([
    { profile: "java-spring", symbol: "com.loja.pedidos.PedidoService", file: "PedidoService.java", line: 42, start: 1, end: line.length },
  ]);
  const cases: [string, string, string, number | null][] = [
    ["at java.base/java.lang.Thread.run(Thread.java:833)", "java.lang.Thread", "Thread.java", 833],
    ["at app//com.x.Api.lambda$main$0(Api.java:7)", "com.x.Api", "Api.java", 7],
    ["at com.x.Pedido$Item.<init>(Pedido.java:5)", "com.x.Pedido$Item", "Pedido.java", 5],
    ["at com.x.ServicoKt.rodar(Servico.kt:3)", "com.x.ServicoKt", "Servico.kt", 3],
    ["at com.x.Sem.linha(Sem.java)", "com.x.Sem", "Sem.java", null],
  ];
  for (const [text, symbol, file, n] of cases) {
    expect(findFrames(text, patterns)).toMatchObject([{ symbol, file, line: n }]);
  }
});

test("ignora o que não é linha de stack trace ou não tem arquivo", () => {
  for (const text of [
    "Caused by: java.lang.IllegalStateException: falhou",
    "at com.x.Proxy$$SpringCGLIB$$0.salvar(<generated>)",
    "at jdk.internal.reflect.NativeMethodAccessorImpl.invoke0(Native Method)",
    "at com.x.A.b(Unknown Source)",
    "Tomcat started on port 8080 (http)",
    "what com.x.A.b(A.java:1)",
  ]) {
    expect(findFrames(text, patterns)).toEqual([]);
  }
});

test("vários trechos na mesma linha, em ordem", () => {
  const text = "at a.B.c(B.java:1) e at d.E.f(E.java:2)";
  expect(findFrames(text, patterns).map((f) => [f.symbol, f.start])).toEqual([["a.B", 0], ["d.E", 21]]);
});

const NODE = String.raw`^\s*at\s+(?:(?<symbol>[^()\r\n]+?) \()?(?:file://)?(?<file>(?:/|\./)[^()\r\n]+?\.(?:[cm]?[jt]s|tsx|jsx)):(?<line>\d+)(?::\d+)?\)?\s*$`;
const PYTHON = String.raw`^\s*File "(?<file>[^"\r\n]+\.py)", line (?<line>\d+), in (?<symbol>[^\r\n]+)$`;
const GO = String.raw`^\s*(?<file>[^\r\n:\t]+\.go):(?<line>\d+)(?: \+0x[\da-fA-F]+)?\s*$`;

test("resolve o formato de frame das novas linguagens, inclusive sem símbolo", () => {
  const parsers = framePatterns([
    { id: "node", label: "Node.js", stack_frame: { pattern: NODE, library: [] }, log_lines: [] },
    { id: "python", label: "Python", stack_frame: { pattern: PYTHON, library: [] }, log_lines: [] },
    { id: "go", label: "Go", stack_frame: { pattern: GO, library: [] }, log_lines: [] },
  ]);
  const frames = [
    ["    at save (file:///repo/app/src/server.mjs:11:4)", "node", "save", "/repo/app/src/server.mjs", 11],
    ["    at /repo/app/src/server.ts:30:1", "node", "/repo/app/src/server.ts", "/repo/app/src/server.ts", 30],
    ['  File "/repo/app/main.py", line 28, in update', "python", "update", "/repo/app/main.py", 28],
    ["\t/repo/api/cmd/main.go:15 +0x5d", "go", "/repo/api/cmd/main.go", "/repo/api/cmd/main.go", 15],
  ] as const;
  for (const [text, profile, symbol, file, line] of frames) {
    expect(findFrames(text, parsers)).toMatchObject([{ profile, symbol, file, line }]);
  }
  expect(findFrames("    at Module._compile (node:internal/modules/cjs/loader:1301:14)", parsers)).toEqual([]);
});
