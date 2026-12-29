import { renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import {
  createDispatcher, defineActions, isActionEnabled, resolveAction, resolveTargetMenu,
  runAction, useActionHandler,
} from "./actions";
import { useDialogAction } from "./actions";

test("a definição e o componente podem bloquear a mesma ação em todas as entradas", () => {
  let allowed = true;
  let ready = true;
  let visible = true;
  const id = "test.run";
  const run = vi.fn();
  defineActions([{ id, title: "test", category: "view", keys: ["mod+u"],
    menu: { kind: "bot", group: 0, order: 0 }, enabled: () => allowed, visible: () => visible }]);
  const hook = renderHook(() => useActionHandler(id, run, () => ready));
  const target = { kind: "bot", id: "b1" } as const;
  const button = resolveAction(id, target, "button")!;
  const item = resolveTargetMenu(target).find((a) => a.id === id)!;
  const dispatch = createDispatcher(() => ({ enabled: true, keymap: {} }));
  const shortcut = () => dispatch(new KeyboardEvent("keydown", { key: "u", ctrlKey: true }), "capture");
  expect(item.disabled).toBe(false);
  for (const state of [[false, true, true], [true, false, true], [true, true, false]]) {
    [allowed, ready, visible] = state;
    expect(isActionEnabled(id, undefined, "palette")).toBe(false);
    expect(button.run()).toBe(false);
    expect(item.run()).toBe(false);
    expect(runAction(id)).toBe(false);
    shortcut();
  }
  expect(run).not.toHaveBeenCalled();
  expect(resolveTargetMenu(target).some((a) => a.id === id)).toBe(false);
  visible = true;
  shortcut();
  expect(run).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ surface: "shortcut" }));
  hook.unmount();
  expect(button.run()).toBe(false);
});

test("o comando de diálogo respeita o bloqueio e entrega o preenchimento uma única vez", () => {
  let allowed = false;
  const receive = vi.fn();
  const payload = { field: "language" };
  defineActions([{ id: "test.dialog", title: "test", category: "view",
    enabled: () => allowed }]);
  const hook = renderHook(() => useDialogAction("test.dialog", receive));
  runAction("test.dialog", payload);
  expect(receive).not.toHaveBeenCalled();
  allowed = true;
  runAction("test.dialog", payload);
  expect(receive).toHaveBeenCalledExactlyOnceWith(payload);
  hook.unmount();
});

test("digitar não varre a página e atalhos permitidos no campo continuam funcionando", () => {
  const id = "test.field";
  const run = vi.fn();
  defineActions([{ id, title: "test", category: "view", keys: ["Escape"], allowIn: ["input"] }]);
  const hook = renderHook(() => useActionHandler(id, run));
  const dispatch = createDispatcher(() => ({ enabled: true, keymap: {} }));
  const field = document.createElement("textarea");
  field.addEventListener("keydown", (event) => dispatch(event, "bubble"));
  const query = vi.spyOn(document, "querySelector");
  try {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    expect(query).not.toHaveBeenCalled();
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(run).toHaveBeenCalledTimes(1);
  } finally {
    query.mockRestore();
    hook.unmount();
  }
});

test("com dois tratando a ação, vale o que diz que é a vez dele; sem nenhum, o último a montar", () => {
  const id = "test.turn";
  let turn = "";
  const [first, last] = [vi.fn(), vi.fn()];
  defineActions([{ id, title: "test", category: "view" }]);
  const a = renderHook(() => useActionHandler(id, first, undefined, undefined, () => turn === "a"));
  const b = renderHook(() => useActionHandler(id, last, undefined, undefined, () => turn === "b"));
  runAction(id);
  expect([first.mock.calls.length, last.mock.calls.length]).toEqual([0, 1]);
  turn = "a";
  runAction(id);
  expect([first.mock.calls.length, last.mock.calls.length]).toEqual([1, 1]);
  a.unmount();
  b.unmount();
});
