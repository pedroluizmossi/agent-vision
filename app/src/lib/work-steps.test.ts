import { expect, test } from "vitest";
import { alikeCommands, isStep, shortDetail, stepsOf } from "./work-steps";

test("as chamadas de dois scripts intercalados viram dois passos", () => {
  const call = (n: number, script?: string) => ({ n, script });
  const parts = stepsOf([call(1, "a"), call(2, "b"), call(3), call(4, "a")], { a: "Mede tudo", b: "Escreve os documentos" });
  expect(parts.map((part) => (isStep(part) ? [part.title, part.items.map((item) => item.n)] : part.n))).toEqual([
    ["Mede tudo", [1, 4]], ["Escreve os documentos", [2]], 3,
  ]);
});

test("comandos que só mudam nos argumentos ficam juntos a partir de três, no lugar do primeiro", () => {
  const bench = (bin: string, n: number) => ({ command: `'/w/bin/${bin}' --bench 400 '${n}' '!hour:Night !zoom:${n}'` });
  const calls = [bench("base", 1), bench("final", 1), { command: "uptime" }, bench("base", 2), { command: undefined }, bench("base", 3), bench("final", 2)];
  const shown = alikeCommands(calls);
  expect(shown[0]).toEqual([calls[0], calls[3], calls[5]]);
  expect(shown.slice(1)).toEqual([calls[1], calls[2], calls[4], calls[6]]);
  // Buscas por textos diferentes não são a mesma coisa.
  const searches = ["um", "dois", "três"].map((text) => ({ command: `rg -n '${text === "três" ? "tres" : text}' src` }));
  expect(alikeCommands(searches)).toEqual(searches);
});

test("o comando perde a pasta da tarefa, o cd para ela e as aspas à toa", () => {
  const roots = ["/home/eu/w/av-1", "/home/eu/repo", null];
  expect(shortDetail("'/home/eu/w/av-1/target/bin/final' --bench 400 '1' 'a b'", roots)).toBe("target/bin/final --bench 400 1 'a b'");
  expect(shortDetail("cd /home/eu/repo && cargo test\n  -p av", roots)).toBe("cargo test -p av");
  expect(shortDetail("cd app && pnpm test", roots)).toBe("cd app && pnpm test");
  // Outra pasta com o mesmo começo fica inteira.
  expect(shortDetail("ls /home/eu/repo-2/src", roots)).toBe("ls /home/eu/repo-2/src");
  expect(shortDetail("type C:\\w\\av-1\\a.rs", ["C:\\w\\av-1"])).toBe("type a.rs");
});
