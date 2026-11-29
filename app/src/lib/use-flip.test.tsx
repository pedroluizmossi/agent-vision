import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { useFlip } from "./use-flip";

/** O jsdom não faz layout: cada item fica 40px abaixo do anterior entre os irmãos com `data-flip-id`. */
function fakeLayout() {
  return vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const el = this as HTMLElement;
    if (!el.dataset.flipId) return new DOMRect(0, 0, 200, 400);
    const siblings = [...(el.parentElement?.children ?? [])].filter((c) => (c as HTMLElement).dataset.flipId);
    return new DOMRect(0, siblings.indexOf(el) * 40, 200, 40);
  });
}

type Call = { id: string; keyframes: Keyframe[] };

function List({ ids, enter }: { ids: string[]; enter?: boolean }) {
  const flip = useFlip<HTMLUListElement>({ enter });
  return (
    <ul ref={flip}>
      {ids.map((id) => (
        <li key={id} data-flip-id={id}>{id}</li>
      ))}
    </ul>
  );
}

/** O MutationObserver avisa numa microtarefa depois do commit do React. */
const settle = () => act(() => Promise.resolve());

describe("useFlip", () => {
  let calls: Call[];

  beforeEach(() => {
    calls = [];
    fakeLayout();
    Element.prototype.animate = vi.fn(function (this: Element, keyframes: Keyframe[]) {
      calls.push({ id: (this as HTMLElement).dataset.flipId ?? "", keyframes });
      return { cancel() {}, onfinish: null, oncancel: null } as unknown as Animation;
    }) as unknown as Element["animate"];
  });

  afterEach(() => {
    vi.restoreAllMocks();
    delete (Element.prototype as Partial<Element>).animate;
    delete document.documentElement.dataset.avMotion;
  });

  it("não anima na montagem", async () => {
    render(<List ids={["a", "b", "c"]} />);
    await settle();
    expect(calls).toEqual([]);
  });

  it("o item que muda de lugar sai da posição antiga e desliza até a nova", async () => {
    const view = render(<List ids={["a", "b", "c"]} />);
    await settle();
    view.rerender(<List ids={["c", "a", "b"]} />);
    await settle();
    const moved = Object.fromEntries(calls.map((c) => [c.id, c.keyframes[0]!.transform]));
    // c estava em 80px e foi para 0: começa 80px abaixo; a e b desceram 40px: começam 40px acima.
    expect(moved).toEqual({ c: "translate(0px, 80px)", a: "translate(0px, -40px)", b: "translate(0px, -40px)" });
    expect(calls.every((c) => c.keyframes[1]!.transform === "translate(0, 0)")).toBe(true);
  });

  it("item novo entra com fade, e sem fade quando a lista tem entrada própria", async () => {
    const view = render(<List ids={["a"]} />);
    await settle();
    view.rerender(<List ids={["a", "b"]} />);
    await settle();
    expect(calls).toEqual([{ id: "b", keyframes: [{ opacity: 0 }, { opacity: 1 }] }]);

    calls = [];
    const quiet = render(<List ids={["x"]} enter={false} />);
    await settle();
    quiet.rerender(<List ids={["x", "y"]} enter={false} />);
    await settle();
    expect(calls).toEqual([]);
  });

  it("com Reduzir animações, não anima", async () => {
    document.documentElement.dataset.avMotion = "always";
    const view = render(<List ids={["a", "b"]} />);
    await settle();
    view.rerender(<List ids={["b", "a"]} />);
    await settle();
    expect(calls).toEqual([]);
  });

  it("item de uma lista dentro de outra só anima pela lista mais próxima", async () => {
    function Nested({ inner }: { inner: string[] }) {
      const outer = useFlip<HTMLUListElement>();
      const flip = useFlip<HTMLUListElement>();
      return (
        <ul ref={outer}>
          <li data-flip-id="card">
            <ul ref={flip}>
              {inner.map((id) => <li key={id} data-flip-id={id}>{id}</li>)}
            </ul>
          </li>
        </ul>
      );
    }
    const view = render(<Nested inner={["h1", "h2"]} />);
    await settle();
    view.rerender(<Nested inner={["h2", "h1"]} />);
    await settle();
    // Uma animação por ajudante (a lista de dentro); o cartão não se mexeu.
    expect(calls.map((c) => c.id).sort()).toEqual(["h1", "h2"]);
  });
});
