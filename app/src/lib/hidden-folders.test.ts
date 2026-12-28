import { expect, test } from "vitest";
import type { Project } from "@/api";
import { hiddenBy, hideIn, showIn, syncProjects } from "./hidden-folders";

const project = (id: string, path: string): Project => ({ id, name: id, path, created_at: "2026-11-24T00:00:00Z" });
const task = (cwd: string, at: number, origin_dir?: string) => ({ cwd, origin_dir, created_at: new Date(at).toISOString() });

test("ocultar pelo menu vale só para a pasta e para as tarefas de antes", () => {
  const hidden = hideIn([], "/tmp/solta", 1000);
  expect(hiddenBy(task("/tmp/solta/", 1000), hidden)).toBe(hidden[0]);
  expect(hiddenBy(task("/tmp/solta", 1001), hidden)).toBeUndefined();
  expect(hiddenBy(task("/tmp/solta/sub", 500), hidden)).toBeUndefined();
  expect(showIn(hidden, "/tmp/solta")).toEqual([]);
});

test("remover um projeto oculta também as subpastas e as worktrees dele", () => {
  const app = project("p1", "/dev/app");
  const hidden = syncProjects([], [app], [], 1000);
  expect(hiddenBy(task("/dev/app/api", 500), hidden)).toBeTruthy();
  expect(hiddenBy(task("/worktrees/av-1", 500, "/dev/app"), hidden)).toBeTruthy();
  expect(hiddenBy(task("/dev/app2", 500), hidden)).toBeUndefined();
  // Ocultar de novo, depois de uma tarefa nova, não solta as subpastas.
  expect(hideIn(hidden, "/dev/app", 2000)).toEqual([{ path: "/dev/app", at: 2000, tree: true }]);
});

test("cadastrar a pasta desfaz a ocultação; sem mudança, a lista é a mesma", () => {
  const hidden = hideIn(hideIn([], "/dev/app", 1000), "/tmp/solta", 1000);
  expect(syncProjects(hidden, [], [project("p2", "/dev/app")], 2000)).toEqual([{ path: "/tmp/solta", at: 1000, tree: false }]);
  expect(syncProjects(hidden, [], [], 2000)).toBe(hidden);
  // A primeira leitura da lista não tem um antes: nada é ocultado.
  const none: typeof hidden = [];
  expect(syncProjects(none, [], [project("p1", "/dev/app")], 2000)).toBe(none);
});
