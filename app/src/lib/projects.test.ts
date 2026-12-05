import { expect, test } from "vitest";
import type { Project } from "@/api";
import { basename, isWithin, pathDepth, relativeTo, samePath, trimPath } from "@/lib/paths";
import { projectOf } from "@/lib/projects";

const project = (name: string, path: string) => ({ id: name, name, path }) as Project;

test("no Linux o projeto mais específico contém o cwd, por componente", () => {
  const projects = [project("raiz", "/home/eu"), project("app", "/home/eu/app/"), project("tudo", "/")];
  expect(projectOf("/home/eu/app/src", projects)?.name).toBe("app");
  expect(projectOf("/home/eu/app", projects)?.name).toBe("app");
  expect(projectOf("/home/eu/apple", projects)?.name).toBe("raiz");
  expect(projectOf("/srv", projects)?.name).toBe("tudo");
  // No Linux a caixa conta: `/Home` é outra pasta.
  expect(projectOf("/Home/eu/app", [project("app", "/home/eu/app")])).toBeUndefined();
  expect(projectOf(null, projects)).toBeUndefined();
});

test("no Windows aceita \\ e /, ignora a caixa e o separador no fim", () => {
  const projects = [project("eu", String.raw`C:\Users\eu`), project("app", "C:\\Users\\eu\\Projetos\\app\\")];
  expect(projectOf(String.raw`c:\users\EU\projetos\APP\src`, projects)?.name).toBe("app");
  expect(projectOf("C:/Users/eu/Projetos/app", projects)?.name).toBe("app");
  expect(projectOf(String.raw`C:\Users\eu\Projetos\apple`, projects)?.name).toBe("eu");
  expect(projectOf(String.raw`D:\Users\eu\Projetos\app`, projects)).toBeUndefined();
  // A forma estendida é a mesma pasta.
  expect(projectOf(String.raw`\\?\C:\Users\eu\Projetos\app\x`, projects)?.name).toBe("app");
});

test("compartilhamento de rede é caminho do Windows", () => {
  const projects = [project("rede", String.raw`\\Servidor\dados\repo`)];
  expect(projectOf(String.raw`\\servidor\DADOS\repo\src`, projects)?.name).toBe("rede");
  expect(projectOf(String.raw`\\?\UNC\servidor\dados\repo`, projects)?.name).toBe("rede");
  expect(projectOf(String.raw`\\outro\dados\repo`, projects)).toBeUndefined();
});

test("caminhos de formatos diferentes nunca se contêm, e `..` não conta como dentro", () => {
  expect(isWithin(String.raw`C:\p`, "/")).toBe(false);
  expect(isWithin("/p", String.raw`C:\p`)).toBe(false);
  expect(isWithin(String.raw`C:\p\..\fora`, String.raw`C:\p`)).toBe(false);
  expect(isWithin(String.raw`C:\x`, "C:\\")).toBe(true);
});

test("mesma pasta, profundidade, nome e caminho relativo nos dois formatos", () => {
  expect(samePath("C:\\Users\\eu\\","c:/users/eu")).toBe(true);
  expect(samePath("/home/eu/", "/home/eu")).toBe(true);
  expect(samePath("/home/eu", "/home/EU")).toBe(false);
  expect(pathDepth(String.raw`C:\a\b`)).toBeGreaterThan(pathDepth(String.raw`C:\a`));
  expect(basename("C:\\Users\\eu\\Projetos\\app\\")).toBe("app");
  expect(basename("C:\\")).toBe("C:\\");
  expect(basename("/home/eu/app/")).toBe("app");
  expect(relativeTo(String.raw`C:\p\src\x.ts`, "c:/P")).toBe("src/x.ts");
  expect(relativeTo("/p/src/x.ts", "/p/")).toBe("src/x.ts");
  expect(relativeTo("/p", "/p")).toBe("");
  expect(relativeTo("/q/x", "/p")).toBeNull();
  expect(trimPath("C:\\p\\")).toBe("C:\\p");
  expect(trimPath("C:\\")).toBe("C:\\");
  expect(trimPath("/p//")).toBe("/p");
  expect(trimPath("/")).toBe("/");
});
