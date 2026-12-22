import { expect, test } from "vitest";
import { fileLink, insideRoots } from "@/lib/file-links";

test("file:// e o caminho do Windows viram caminho e linha em qualquer lugar", () => {
  expect(fileLink("file:///C:/Games/p/raster/mod.rs", false)).toEqual({ path: "C:/Games/p/raster/mod.rs" });
  expect(fileLink("file:///C:/Games/meu%20jogo/a.rs#L42-L50", false)).toEqual({ path: "C:/Games/meu jogo/a.rs", line: 42 });
  expect(fileLink("file://localhost/home/ana/a.rs", false)).toEqual({ path: "/home/ana/a.rs" });
  expect(fileLink("C:\\Games\\p\\a.rs:7", false)).toEqual({ path: "C:\\Games\\p\\a.rs", line: 7 });
  expect(fileLink("file://servidor/pasta/a.rs", false)).toBeNull();
});

test("caminho do Unix e relativo só na conversa de um agent; endereço da rede nunca", () => {
  expect(fileLink("/home/ana/a.rs:12:3", true)).toEqual({ path: "/home/ana/a.rs", line: 12 });
  expect(fileLink("src/a.rs#L4", true)).toEqual({ path: "src/a.rs", line: 4 });
  expect(fileLink("mod.rs:12", true)).toEqual({ path: "mod.rs", line: 12 });
  expect(fileLink("/home/ana/a.rs", false)).toBeNull();
  for (const url of ["https://a.com/b.rs:12", "mailto:ana@a.com", "#titulo", "//a.com/b", "javascript:alert(1)", ""]) {
    expect(fileLink(url, true), url).toBeNull();
  }
});

test("só abre o que fica dentro das pastas da tarefa", () => {
  const roots = ["C:\\Games\\p"];
  expect(insideRoots("c:/games/P/raster/mod.rs", roots, roots[0]!)).toBe("raster/mod.rs");
  expect(insideRoots("C:/Users/ana/segredo.txt", roots, roots[0]!)).toBeNull();
  expect(insideRoots("C:/Games/p/../outro/a.rs", roots, roots[0]!)).toBeNull();
  expect(insideRoots("./a.rs", ["/repo"], "/repo/app")).toBe("app/a.rs");
  expect(insideRoots("../a.rs", ["/repo"], "/repo/app")).toBeNull();
});
