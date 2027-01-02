import { expect, test } from "vitest";
import { contextGroups } from "./registry";

test("a busca encontra a pasta exata mesmo entre muitos prefixos mais curtos", () => {
  const folders = ["lib1/", "lib2/", "lib3/", "lib4/", "lib5/", "src/components/lib/"];
  const groups = contextGroups({ files: ["lib.ts"], folders }, "lib");
  expect(groups.map(group => group.id)).toEqual(["folders", "files"]);
  expect(groups[0].items[0].choice).toEqual({ kind: "path", path: "src/components/lib/" });
  expect(groups[1].items[0].choice).toEqual({ kind: "path", path: "lib.ts" });
});

test("a barra final diferencia uma pasta do arquivo com o mesmo nome em outro caminho", () => {
  const groups = contextGroups({ files: ["lib"], folders: ["src/lib/"] }, "lib/");
  expect(groups.map(group => group.id)).toEqual(["folders"]);
});

test("Enter mantém o arquivo à frente de uma pasta que só combina por letras soltas", () => {
  const scope = { files: ["app/src/api.ts"], folders: ["app/src/lib/"] };
  for (const query of ["api", ""]) {
    expect(contextGroups(scope, query)[0].items[0].choice).toEqual({ kind: "path", path: "app/src/api.ts" });
  }
});

test("com algo achado num serviço, os arquivos deixam espaço para ele; sem nada, a lista é a de sempre", () => {
  const files = Array.from({ length: 30 }, (_, i) => `src/login${i}.ts`);
  const issue = { ref: { kind: "work_item" as const, provider: "github", id: "12" }, label: "#12 Login" };
  const count = (options?: (typeof issue)[]) => contextGroups({ files, folders: [], options }, "login").find(group => group.id === "files")!.items.length;
  expect([count([issue]), count([]), count()]).toEqual([5, 30, 30]);
});
