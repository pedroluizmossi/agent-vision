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
