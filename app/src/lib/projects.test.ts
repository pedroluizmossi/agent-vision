import { expect, test } from "vitest";
import { daemonPath } from "@/lib/projects";

test("pasta da distro do WSL vira o caminho do Linux", () => {
  expect(daemonPath("\\\\wsl.localhost\\Ubuntu\\home\\eu\\app")).toBe("/home/eu/app");
  expect(daemonPath("\\\\wsl$\\Ubuntu-24.04\\home\\eu\\")).toBe("/home/eu");
  expect(daemonPath("\\\\WSL.LOCALHOST\\Debian")).toBe("/");
});

test("unidade do Windows vira /mnt/<letra>", () => {
  expect(daemonPath("C:\\Users\\eu\\Projetos")).toBe("/mnt/c/Users/eu/Projetos");
  expect(daemonPath("D:\\")).toBe("/mnt/d");
  expect(daemonPath("E:")).toBe("/mnt/e");
});

test("caminho do Linux e compartilhamento de rede passam como estão", () => {
  expect(daemonPath("/home/eu/app")).toBe("/home/eu/app");
  expect(daemonPath("\\\\servidor\\pasta")).toBe("\\\\servidor\\pasta");
});

test("com o daemon nativo do Windows o caminho passa como está", () => {
  expect(daemonPath("C:\\Users\\eu\\Projetos", "windows")).toBe("C:\\Users\\eu\\Projetos");
  expect(daemonPath("C:\\Users\\eu\\Projetos", "linux")).toBe("/mnt/c/Users/eu/Projetos");
});
