import { act, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { useElementAtLeast } from "@/hooks/use-element-width";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("useElementAtLeast só redesenha ao cruzar o limite", () => {
  let width = 400;
  let notify = () => {};
  let renders = 0;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(() => new DOMRect(0, 0, width, 100));
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback: () => void) { notify = callback; }
    observe() {}
    disconnect() {}
  });
  function Probe() {
    renders++;
    const [ref, wide] = useElementAtLeast<HTMLDivElement>(720, false);
    return <div ref={ref}>{wide ? "larga" : "estreita"}</div>;
  }
  const resize = (next: number) => act(() => { width = next; notify(); });
  render(<Probe />);
  const initial = renders;
  for (let next = 401; next < 720; next++) resize(next);
  expect(renders).toBe(initial);
  resize(720);
  expect(screen.getByText("larga")).toBeTruthy();
  const crossed = renders;
  // O React pode refazer uma vez o render do primeiro `setState` igual; depois, nenhum.
  for (let next = 721; next < 900; next++) resize(next);
  expect(renders).toBeLessThanOrEqual(crossed + 1);
  resize(719);
  expect(screen.getByText("estreita")).toBeTruthy();
});
