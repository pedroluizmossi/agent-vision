import { mount } from "@ui-sdk/core/testing";
import { expect, test, vi } from "vitest";
import { board, type BoardMove } from "./board";

const markup = `<root>
  <list value="running"><card value="a">A</card></list>
  <list value="done"><card value="b">B</card></list>
  <list value="cancelled"></list>
</root>`;

function setup(accepts?: (key: string, from: string, to: string) => boolean) {
  const onMove = vi.fn<(move: BoardMove) => void>();
  const lists = { running: ["a"], done: ["b"], cancelled: [] };
  const view = mount(board, { lists, onMove, accepts, message: () => "" }, markup);
  return { view, onMove, lists };
}

test("mover um cartão pede a mudança e deixa as listas com quem manda nelas", () => {
  const { view, onMove, lists } = setup();
  try {
    expect(view.api.transfer.move("a", "cancelled", 0)).toBe(false);
    expect(onMove).toHaveBeenCalledWith({ key: "a", from: "running", to: "cancelled", reason: "imperative" });
    expect(view.state.lists).toEqual(lists);
    expect(view.state.moving).toBeNull();
  } finally {
    view.unmount();
  }
});

test("uma coluna que não aceita o cartão não recebe o pedido", () => {
  const { view, onMove } = setup((_key, from, to) => from === "running" && to === "cancelled");
  try {
    view.api.transfer.move("b", "cancelled", 0);
    view.api.transfer.move("a", "done", 0);
    expect(onMove).not.toHaveBeenCalled();
    view.api.transfer.move("a", "running", 0);
    expect(onMove).not.toHaveBeenCalled();
    view.api.transfer.move("a", "cancelled", 0);
    expect(onMove).toHaveBeenCalledTimes(1);
  } finally {
    view.unmount();
  }
});

test("ao pegar um cartão, só as colunas que o aceitam ficam marcadas", () => {
  const { view } = setup((_key, _from, to) => to === "cancelled");
  try {
    expect(view.root.getAttribute("role")).toBe("group");
    expect(view.part("list", "cancelled")!.getAttribute("role")).toBe("list");
    expect(view.part("card", "a")!.getAttribute("role")).toBe("listitem");
    view.api.transfer.grab("a");
    expect(view.root.hasAttribute("data-moving")).toBe(true);
    expect(view.part("card", "a")!.hasAttribute("data-moving")).toBe(true);
    expect(view.part("list", "cancelled")!.hasAttribute("data-accepts")).toBe(true);
    expect(view.part("list", "done")!.hasAttribute("data-accepts")).toBe(false);
    expect(view.part("list", "running")!.hasAttribute("data-accepts")).toBe(false);
    view.api.transfer.moveTo("cancelled", 0);
    expect(view.part("list", "cancelled")!.hasAttribute("data-over")).toBe(true);
    view.api.transfer.cancel();
    expect(view.root.hasAttribute("data-moving")).toBe(false);
    expect(view.part("list", "cancelled")!.hasAttribute("data-accepts")).toBe(false);
  } finally {
    view.unmount();
  }
});

test("o menu de ações do cartão não inicia um arrasto", () => {
  const { view } = setup();
  try {
    const card = view.part("card", "a")!;
    const button = card.appendChild(document.createElement("button"));
    const pointerdown = vi.spyOn(view.api.transfer, "pointerdown");
    button.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0 }));
    expect(pointerdown).not.toHaveBeenCalled();
    card.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0 }));
    expect(pointerdown).toHaveBeenCalledTimes(1);
  } finally {
    view.unmount();
  }
});
