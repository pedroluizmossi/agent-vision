import { expect, test } from "vitest";
import { ASK_MAX_LINES, askPrompt, fenceLanguage, isPrefill, lineReference, projectRelative } from "@/lib/ask-agent";

const labels = {
  header: (reference: string) => `Em \`${reference}\`:`,
  truncated: (shown: number, total: number) => `(cortado: ${shown} de ${total} linhas)`,
};

test("monta o cabeçalho, o bloco com a linguagem e deixa uma linha vazia para o pedido", () => {
  const prompt = askPrompt("src/app.ts", { start: 10, end: 11, text: "const a = 1;\nconst b = 2;\n" }, labels);
  expect(prompt).toBe("Em `src/app.ts:L10-L11`:\n\n```ts\nconst a = 1;\nconst b = 2;\n```\n\n");
});

test("uma linha só vira L10; sem trecho fica só o caminho", () => {
  expect(lineReference("a.rs", 10, 10)).toBe("a.rs:L10");
  expect(askPrompt("a.rs", { start: 3, end: 3, text: "fn main() {}" }, labels)).toBe("Em `a.rs:L3`:\n\n```rust\nfn main() {}\n```\n\n");
  expect(askPrompt("a.rs", null, labels)).toBe("Em `a.rs`:\n\n");
});

test("corta trechos grandes e avisa no próprio prompt", () => {
  const text = Array.from({ length: 250 }, (_, i) => `linha ${i + 1}`).join("\n");
  const prompt = askPrompt("notas.txt", { start: 1, end: 250, text }, labels);
  expect(prompt).toContain("Em `notas.txt:L1-L250`:");
  expect(prompt).toContain(`linha ${ASK_MAX_LINES}\n\`\`\``);
  expect(prompt).not.toContain(`linha ${ASK_MAX_LINES + 1}`);
  expect(prompt.endsWith("```\n(cortado: 200 de 250 linhas)\n\n")).toBe(true);
});

test("a cerca fica mais longa que as crases do trecho", () => {
  expect(askPrompt("README.md", { start: 1, end: 1, text: "```sh" }, labels)).toContain("````markdown\n```sh\n````");
});

test("linguagem pelo nome do arquivo", () => {
  expect(fenceLanguage("app/src/x.tsx")).toBe("tsx");
  expect(fenceLanguage("Dockerfile")).toBe("dockerfile");
  expect(fenceLanguage("LICENSE")).toBe("");
  expect(fenceLanguage(".gitignore")).toBe("");
});

test("caminho relativo ao projeto quando a tarefa roda numa subpasta", () => {
  expect(projectRelative("x.ts", "/p/app", "/p")).toBe("app/x.ts");
  expect(projectRelative("x.ts", "/p/", "/p")).toBe("x.ts");
  expect(projectRelative("x.ts", "/outra", "/p")).toBe("/outra/x.ts");
  // Worktree de um repositório acima do projeto: os arquivos partem da raiz do repositório.
  expect(projectRelative("p/src/x.ts", "/r", "/r/p")).toBe("src/x.ts");
  expect(projectRelative("x.ts", "/p/app", undefined)).toBe("x.ts");
});

test("caminho relativo ao projeto no Windows sai com /, sem diferenciar maiúsculas", () => {
  expect(projectRelative("src/x.ts", String.raw`C:\Users\eu\p\app`, String.raw`c:\users\eu\P`)).toBe("app/src/x.ts");
  expect(projectRelative("x.ts", "C:\\p\\", "C:/p")).toBe("x.ts");
  expect(projectRelative("src/x.ts", String.raw`D:\outra`, String.raw`C:\p`)).toBe(String.raw`D:\outra\src\x.ts`);
});

test("reconhece o payload de preenchimento", () => {
  expect(isPrefill({ kind: "prefill", prompt: "a", cwd: "/p" })).toBe(true);
  expect(isPrefill({ prompt: "a", cwd: "/p", agent: "codex" })).toBe(false);
  expect(isPrefill(undefined)).toBe(false);
});
