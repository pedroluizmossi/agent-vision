import { beforeEach, expect, test } from "vitest";
import { act, renderHook } from "@testing-library/react";
import type { BrowserTab } from "./browser-plugin";
import { browserTabs, groupTabs, moveTo, nextAfter, useBrowserArrangement } from "./browser-tabs";

const tab = (id: string, more: Partial<BrowserTab> = {}): BrowserTab => ({ id, title: id, url: `https://${id}.com/`, active: false, ...more });
beforeEach(browserTabs.reset);

test("fixadas, as do usuário e as de cada tarefa, com a nova no fim do grupo", () => {
  const tabs = [tab("nova"), tab("x", { tasks: ["t1"] }), tab("a"), tab("y", { tasks: ["t1", "t2"] }), tab("p")];
  const groups = groupTabs(tabs, ["p", "a", "x"], ["p"]);
  expect(groups.map((group) => [group.key, group.tabs.map((t) => t.id).join()])).toEqual([["pinned", "p"], ["mine", "a,nova"], ["t1", "x"], ["t2", "y"]]);
});

test("mover põe a aba no lugar da outra, nos dois sentidos", () => {
  expect(moveTo(["a", "b", "c"], "a", "c")).toEqual(["b", "c", "a"]);
  expect(moveTo(["a", "b", "c"], "c", "a")).toEqual(["c", "a", "b"]);
  expect(moveTo(["a", "b"], "a", "sumiu")).toEqual(["a", "b"]);
});

test("fechada a que está à vista, aparece a seguinte, ou a anterior", () => {
  const tabs = [tab("a"), tab("b", { active: true }), tab("c")];
  expect(nextAfter(tabs, ["b"])).toBe("c");
  expect(nextAfter(tabs, ["b", "c"])).toBe("a");
  expect(nextAfter(tabs, ["a"])).toBeUndefined();
  expect(nextAfter(tabs, ["a", "b", "c"])).toBeUndefined();
});

test("a ordem é a em que as abas apareceram, mesmo que a lista mude, e a que fechou sai", () => {
  const { result } = renderHook(() => useBrowserArrangement());
  act(() => browserTabs.see(["a", "b"]));
  act(() => browserTabs.see(["c", "b", "a"]));
  expect(result.current.order).toEqual(["a", "b", "c"]);
  act(() => browserTabs.see(["c", "a"]));
  expect(result.current.order).toEqual(["a", "c"]);
});

test("o painel que reabre ainda sem a lista não apaga a ordem escolhida", () => {
  const { result } = renderHook(() => useBrowserArrangement());
  act(() => browserTabs.see(["a", "b"]));
  act(() => browserTabs.move(["a", "b"], "b", "a"));
  act(() => browserTabs.see([]));
  act(() => browserTabs.see(["a", "b"]));
  expect(result.current.order).toEqual(["b", "a"]);
});

test("a última fechada volta primeiro, e a vazia não é lembrada", () => {
  browserTabs.remember([tab("a"), tab("vazia", { url: "about:blank" })]);
  browserTabs.remember([tab("b")]);
  expect([browserTabs.takeClosed()?.title, browserTabs.takeClosed()?.title, browserTabs.takeClosed()]).toEqual(["b", "a", undefined]);
});
