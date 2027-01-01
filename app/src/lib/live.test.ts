import { describe, expect, test } from "vitest";
import { activityItems, byStart, lineKeys, toolAction, toolDetail } from "@/lib/live";

describe("lineKeys", () => {
  test("usa o seq, ou horário, tipo e texto; repetidas ganham sufixo e a janela que desliza mantém as keys", () => {
    expect(lineKeys([{ seq: 4, kind: "agent", text: "a" }])).toEqual(["s4"]);
    const a = { at: "2026-11-28T10:00:00Z", kind: "agent", text: "olá" };
    const b = { at: "2026-11-28T10:00:01Z", kind: "tool", text: "ls" };
    const c = { at: "2026-11-28T10:00:02Z", kind: "agent", text: "pronto" };
    const before = lineKeys([a, b]);
    const after = lineKeys([b, c]);
    expect(after[0]).toBe(before[1]);
    expect(new Set([...before, ...after]).size).toBe(3);
    expect(lineKeys([b, b])).toEqual([before[1], `${before[1]}#1`]);
  });
});

describe("activityItems", () => {
  test("junta chamadas de ferramenta seguidas num bloco e separa a fala do agent", () => {
    const items = activityItems([
      { seq: 1, kind: "agent", text: "Vou ler os arquivos." },
      { seq: 2, kind: "tool", text: "Read /a.ts" },
      { seq: 3, kind: "tool", text: "Bash cd app && pnpm test" },
      { seq: 4, kind: "agent", text: "Pronto." },
      { seq: 5, kind: "tool", text: "TodoWrite" },
    ]);
    expect(items.map((item) => item.kind)).toEqual(["line", "tools", "line", "tools"]);
    const tools = items[1]!;
    if (tools.kind !== "tools") throw new Error("bloco esperado");
    expect(tools.tools.map(({ name, detail }) => [name, detail])).toEqual([["Read", "/a.ts"], ["Bash", "cd app && pnpm test"]]);
    expect(tools.key).toBe("tools:s2");
    const lone = items[3]!;
    expect(lone.kind === "tools" && lone.tools[0]!.detail).toBe("");
  });
});

describe("byStart", () => {
  const item = (id: string, started_at: string | null) => ({ id, started_at });

  test("ordena por início, sem início no fim e empate pelo id", () => {
    const list = [
      item("c", null),
      item("b", "2026-11-28T10:05:00Z"),
      item("a", "2026-11-28T10:05:00Z"),
      item("d", "2026-11-28T09:00:00Z"),
    ];
    expect([...list].sort(byStart).map((i) => i.id)).toEqual(["d", "a", "b", "c"]);
  });

  test("a ordem não depende da atividade recente", () => {
    const quiet = { ...item("x", "2026-11-28T09:00:00Z"), last_event_at: "2026-11-28T09:01:00Z" };
    const busy = { ...item("y", "2026-11-28T10:00:00Z"), last_event_at: "2026-11-28T11:00:00Z" };
    expect([busy, quiet].sort(byStart).map((i) => i.id)).toEqual(["x", "y"]);
  });
});

test.each([
  ["test", [
    "vitest run", "npx jest", "pytest -q", "cargo test -p av-core", "npm test", "npm run test", "pnpm test:unit", "pnpm run test", "yarn test",
    "cargo nextest run", "cargo +nightly test", "go test ./...", "mvn test", "./mvnw -B -pl loja test", "mvn -q clean test", "./mvnw.cmd test",
    "gradle test", "./gradlew --offline test", "gradlew.bat test", "python -m pytest", "python3 -m unittest discover", ".venv/bin/python -I -B -m unittest",
    "node --test", "node --import tsx --test src", "bun test", "cd api && go test ./...", "cd x && ./mvnw -B test", "pnpm --filter web test",
  ]],
  ["build", [
    "cargo build --release", "cargo run build", "npm run build", "pnpm build", "yarn run build", "go build ./cmd/api", "mvn package", "./mvnw -DskipTests package",
    "mvn clean package", "mvn compile", "gradle build", "./gradlew build", "bun run build", "cd api && go build",
  ]],
  ["command", [
    "git status", "go vet ./...", "cargo clippy", "mvn -v", "gradle tasks", "python -m http.server", "node index.js", "bun install",
    // O `test` é de outro comando.
    "cargo --version && test -f Cargo.toml", "go version; test -d src", "node server.js | grep test", "ls build", "cat testes.md",
  ]],
])("reconhece %s nos comandos de cada linguagem", (action, lines) => {
  for (const line of lines) expect(toolAction(`Bash ${line}`), line).toBe(action);
});

test("muitas opções entre aspas não travam o reconhecimento", () => {
  const options = Array.from({ length: 60 }, (_, i) => `"-Popcao${i}=1"`).join(" ");
  const start = performance.now();
  expect(toolAction(`Bash ./gradlew ${options} assemble`)).toBe("command");
  expect(toolAction(`Bash ./gradlew ${options} test`)).toBe("test");
  expect(performance.now() - start).toBeLessThan(1000);
});

test("o texto de um commit que cita um teste continua como era", () => {
  expect(toolAction('Bash git commit -m "cargo test"')).toBe("test");
  expect(toolAction('Bash git commit -m "ajusta os testes"')).toBe("command");
});

test("identifica ações de ferramentas sem mostrar o script no resumo", () => {
  expect(toolAction("exec await eval(load(''))('pnpm vitest run')")).toBe("test");
  expect(toolAction("mcp__Claude_Browser__navigate http://localhost")).toBe("browser");
  expect(toolAction("wait")).toBe("wait");
  expect(toolAction("run_command cargo test")).toBe("test");
  expect(toolAction("Bash pnpm typecheck")).toBe("types");
  expect(toolDetail("apply_patch *** Update File: app/src/Dashboard.tsx")).toBe("Dashboard.tsx");
  expect(toolDetail("exec const data = {}")).toBe("");
  expect(toolDetail("ferramentaX argumento")).toBe("ferramentaX");
});
