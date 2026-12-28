import { expect, test, vi } from "vitest";
import { actionCatalog, runAction } from "@/lib/actions";
import { resolveTargetMenu as resolveMenu } from "@/lib/actions";
import "./registry";
import "@/lib/app-actions";
import type { MenuTarget } from "./registry";

test("ordena por grupo e revalida a ação com o alvo recebido", () => {
  const copy = vi.fn();
  const target: MenuTarget = { kind: "file", path: "src/main.ts", scope: { kind: "project", id: "p" },
    open: vi.fn(), copy, close: vi.fn() };
  expect(resolveMenu(target).map((item) => item.id)).toEqual([
    "context.file.open", "context.file.copy", "context.file.close",
  ]);
  expect(runAction("context.file.copy")).toBe(false);
  expect(runAction("context.file.copy", { kind: "message", copy, text: "oi" })).toBe(false);
  expect(runAction("context.file.close", { ...target, close: undefined })).toBe(false);
  expect(runAction("context.file.copy", target)).toBe(true);
  expect(copy).toHaveBeenCalledExactlyOnceWith(target.path);
  expect(actionCatalog().some((item) => item.contextual)).toBe(false);
});

test("uma ação desabilitada não pode ser executada pelo catálogo", () => {
  const target: MenuTarget = { kind: "project", cwd: "/site" };
  // Sem o host do domínio montado ninguém executa: a ação aparece desligada e o catálogo recusa.
  expect(resolveMenu(target).map(({ id, disabled }) => [id, disabled])).toEqual([
    ["project.copyPath", true], ["project.add", true], ["project.hide", true],
  ]);
  expect(runAction("project.add", target)).toBe(false);
});
