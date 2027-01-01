import { expect, test } from "vitest";
import { patchLines, reviewMessage } from "@/lib/review-comments";

const patch = `diff --git a/src/a.ts b/src/a.ts
index 1..2 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -10,3 +10,4 @@ function x() {
 const a = 1;
-const b = 2;
+const b = 3;
+const c = \`4\`;
 return a;
`;

test("numera as linhas do patch como no arquivo", () => {
  const lines = patchLines(patch);
  expect(lines.map((l) => [l.kind, l.line])).toEqual([
    ["hunk", null],
    ["context", 10],
    ["del", 11],
    ["add", 11],
    ["add", 12],
    ["context", 13],
  ]);
});

test("o aviso de fim de arquivo sem quebra de linha não conta como linha", () => {
  const lines = patchLines("@@ -1,2 +1,2 @@\n b\n-c\n\\ No newline at end of file\n+d\n\\ No newline at end of file\n");
  expect(lines.map((l) => [l.kind, l.line])).toEqual([
    ["hunk", null],
    ["context", 1],
    ["del", 2],
    ["hunk", null],
    ["add", 2],
    ["hunk", null],
  ]);
});

test("mensagem ordena por arquivo e linha, cita o código e marca linhas removidas", () => {
  const lines = patchLines(patch);
  const message = reviewMessage(
    [
      { path: "src/a.ts", line: 12, kind: "add", code: lines[4].text, text: "use número\nnão string" },
      { path: "src/a.ts", line: 11, kind: "del", code: lines[2].text, text: "por que remover?" },
      { path: "src/b.ts", line: 1, kind: "add", code: "+", text: "  " },
    ],
    "Comentários da revisão:",
    "removida",
  );
  expect(message).toBe(
    "Comentários da revisão:\n\n" +
      "- `src/a.ts:11` (removida)\n  > `const b = 2;`\n  por que remover?\n" +
      "- `src/a.ts:12`\n  > `const c = '4';`\n  use número\n  não string",
  );
});

test("arquivo só renomeado não tem linha para comentar", () => {
  const lines = patchLines("diff --git a/a.ts b/b.ts\nsimilarity index 100%\nrename from a.ts\nrename to b.ts\n");
  expect(lines).toHaveLength(4);
  expect(lines.every((line) => line.kind === "hunk" && line.line === null)).toBe(true);
});
