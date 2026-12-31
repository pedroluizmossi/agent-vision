import { expect, test } from "vitest";
import { readingMessage, rememberReading, restoreReading } from "./scroll-memory";

/** Uma área de 100 px com mensagens das alturas dadas: o jsdom não tem layout. */
function area(heights: Record<string, number>) {
  const el = document.createElement("div");
  const total = Object.values(heights).reduce((sum, height) => sum + height, 0);
  Object.defineProperties(el, { scrollHeight: { value: total }, clientHeight: { value: 100 } });
  el.getBoundingClientRect = () => ({ top: 0 }) as DOMRect;
  let above = 0;
  for (const [id, height] of Object.entries(heights)) {
    const row = document.createElement("li");
    const start = above;
    row.dataset.message = id;
    row.getBoundingClientRect = () => ({ top: start - el.scrollTop, bottom: start + height - el.scrollTop }) as DOMRect;
    el.append(row);
    above += height;
  }
  return el;
}

test("volta à mesma mensagem mesmo com menos histórico montado acima", () => {
  const before = area({ a: 300, b: 200, c: 400, d: 500 });
  before.scrollTop = 550;
  rememberReading("t1", before);
  expect(readingMessage("t1")).toBe("c");
  const after = area({ c: 400, d: 500 });
  restoreReading("t1", after);
  expect(after.scrollTop).toBe(50);
});

test("no fim da conversa não guarda mensagem, e a volta não mexe na rolagem", () => {
  const el = area({ a: 300, b: 200 });
  el.scrollTop = 400;
  rememberReading("t2", el);
  expect(readingMessage("t2")).toBeUndefined();
  el.scrollTop = 7;
  restoreReading("t2", el);
  expect(el.scrollTop).toBe(7);
});

test("a conversa em uso não é esquecida quando outras 50 passam pela tela", () => {
  const el = area({ a: 300, b: 200 });
  rememberReading("em-uso", el);
  for (let i = 0; i < 49; i++) rememberReading(`outra-${i}`, el);
  rememberReading("em-uso", el);
  rememberReading("outra-49", el);
  expect(readingMessage("em-uso")).toBe("a");
  expect(readingMessage("outra-0")).toBeUndefined();
});
