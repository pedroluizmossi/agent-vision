import { expect, test } from "vitest";
import { fileLink, insideRoots, selectedFile } from "@/lib/file-links";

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

test("um trecho selecionado só é arquivo quando tem cara de caminho", () => {
  expect(selectedFile(" src/main.ts:42 ")).toEqual({ path: "src/main.ts", line: 42 });
  expect(selectedFile("`crates/core/src/a.rs:10:5`,")).toEqual({ path: "crates/core/src/a.rs", line: 10 });
  expect(selectedFile("a.rs:12")).toEqual({ path: "a.rs", line: 12 });
  expect(selectedFile("git.1:20")).toEqual({ path: "git.1", line: 20 });
  expect(selectedFile("a.rs:12-20")).toEqual({ path: "a.rs", line: 12 });
  expect(selectedFile("src/a.rs:12-20")).toEqual({ path: "src/a.rs", line: 12 });
  expect(fileLink("README.md:10-20", true)).toEqual({ path: "README.md", line: 10 });
  expect(selectedFile("C:\\p\\a.rs")).toEqual({ path: "C:\\p\\a.rs" });
  expect(selectedFile("(/p/a.rs).")).toEqual({ path: "/p/a.rs" });
  for (const text of ["", "Node.js", "e/ou", "veja src/main.ts", "https://a.com/b.js", "src/", "127.0.0.1:3000"]) expect(selectedFile(text)).toBeNull();
});
