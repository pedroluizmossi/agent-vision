import { afterEach, expect, test } from "vitest";
import { jumpToCall } from "./transcript-reveal";

const native = Element.prototype.scrollIntoView;
afterEach(() => {
  document.body.innerHTML = "";
  Element.prototype.scrollIntoView = native;
});

test("com a mesma conversa duas vezes na tela, rola a de onde veio o clique", () => {
  const conversation = (name: string) => `<section id="${name}"><div data-message="m1"><p data-call="c1"></p></div><footer><button></button></footer></section>`;
  document.body.innerHTML = conversation("cartao") + conversation("painel");
  const scrolled = (from: Element | null) => {
    const seen: string[] = [];
    Element.prototype.scrollIntoView = function (this: Element) { seen.push(this.closest("section")!.id); };
    jumpToCall({ id: "c1", message: "m1" }, from);
    return seen[0];
  };
  expect(scrolled(document.querySelector("#painel button"))).toBe("painel");
  expect(scrolled(document.querySelector("#cartao button"))).toBe("cartao");
  expect(scrolled(null)).toBe("cartao");
});
