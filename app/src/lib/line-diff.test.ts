import { expect, test } from "vitest";
import { editDiff, lineDiff } from "./line-diff";

test("a linha usada só como âncora vira contexto, e só a nova conta", () => {
  expect(lineDiff("ancora", "ancora\nnova")).toEqual({ lines: [" ancora", "+nova"], added: 1, removed: 0 });
  expect(lineDiff("ancora", "nova\nancora")).toEqual({ lines: ["+nova", " ancora"], added: 1, removed: 0 });
});

test("só as linhas trocadas no meio aparecem como tiradas e postas", () => {
  expect(lineDiff("a\nb\nc\nd\ne", "a\nB\nc\nD\ne"))
    .toEqual({ lines: [" a", "-b", "+B", " c", "-d", "+D", " e"], added: 2, removed: 2 });
  // Linhas repetidas não contam duas vezes no começo e no fim.
  expect(lineDiff("x\nx", "x\nx\nx")).toMatchObject({ added: 1, removed: 0 });
});

test("trecho novo, apagado, igual e com linha que começa com sinal", () => {
  expect(lineDiff("", "a\nb")).toEqual({ lines: ["+a", "+b"], added: 2, removed: 0 });
  expect(lineDiff("a\nb", "")).toEqual({ lines: ["-a", "-b"], added: 0, removed: 2 });
  expect(lineDiff("a", "a")).toEqual({ lines: [" a"], added: 0, removed: 0 });
  expect(lineDiff("- item", "- item\n+ outro")).toEqual({ lines: [" - item", "++ outro"], added: 1, removed: 0 });
});

test("um trecho grande demais vira troca inteira, sem perder o começo e o fim iguais", () => {
  const side = (name: string) => ["igual", ...Array.from({ length: 600 }, (_, i) => `${name}${i}`), "fim"].join("\n");
  const diff = lineDiff(side("a"), side("b"));
  expect(diff).toMatchObject({ added: 600, removed: 600 });
  expect([diff.lines[0], diff.lines.at(-1)]).toEqual([" igual", " fim"]);
});

test("lê os nomes do Claude Code e do Oh My Pi, e ignora o que não é texto", () => {
  expect(editDiff({ old_string: "a", new_string: "b" }).lines).toEqual(["-a", "+b"]);
  expect(editDiff({ oldText: "a", newText: "a\nb" })).toMatchObject({ added: 1, removed: 0 });
  expect(editDiff({ old_string: 1 })).toEqual({ lines: [], added: 0, removed: 0 });
});

test("a quebra do fim não conta como linha a mais contra o nada", () => {
  expect(lineDiff("foo\n", "")).toEqual({ lines: ["-foo"], added: 0, removed: 1 });
  expect(lineDiff("", "a\nb\n")).toEqual({ lines: ["+a", "+b"], added: 2, removed: 0 });
  expect(lineDiff("", "\n")).toMatchObject({ added: 1 });
});
