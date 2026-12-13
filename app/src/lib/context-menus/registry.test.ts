import { expect, test, vi } from "vitest";
import { actionCatalog, runAction } from "@/lib/actions";
import { resolveTargetMenu as resolveMenu } from "@/lib/actions";
import "./registry";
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
  const target: MenuTarget = { kind: "project", cwd: "/site", opening: false, terminal: vi.fn(),
    copy: vi.fn(), open: vi.fn(), conversation: vi.fn(), editor: vi.fn(), adding: true, add: vi.fn(), remove: vi.fn() };
  expect(resolveMenu(target).map(({ id, disabled }) => [id, disabled])).toEqual([
    ["context.project.copy", false], ["context.project.add", true],
  ]);
  expect(runAction("context.project.add", target)).toBe(false);
  expect(target.add).not.toHaveBeenCalled();
});
