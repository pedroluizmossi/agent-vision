import { afterEach, beforeEach, expect, test, vi } from "vitest";

const KEY = "av.drafts";
const draft = (text: string) => ({ text, revision: "r1" });
const stored = () => JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, { text: string }>;
/** Outra janela do app: o mesmo armazenamento, com a própria memória. */
async function openWindow() {
  vi.resetModules();
  return import("@/lib/file-drafts");
}
const wait = () => vi.advanceTimersByTime(500);
/** O navegador avisa as outras janelas da gravação. */
const notify = () => window.dispatchEvent(new StorageEvent("storage", { key: KEY }));

beforeEach(() => {
  localStorage.clear();
  vi.useFakeTimers();
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

test("cada janela grava só as edições que mudou e preserva as da outra", async () => {
  const [a, b] = [await openWindow(), await openWindow()];
  a.getDraft("x");
  b.getDraft("x");
  a.setDraft("project:p:a.ts", draft("de A"));
  wait();
  expect(Object.keys(stored())).toEqual(["project:p:a.ts"]);
  b.setDraft("project:p:b.ts", draft("de B"));
  wait();
  expect(Object.keys(stored()).sort()).toEqual(["project:p:a.ts", "project:p:b.ts"]);

  // Descartar numa não apaga a da outra, e a outra não traz de volta o que foi descartado.
  a.dropDraft("project:p:a.ts");
  wait();
  expect(Object.keys(stored())).toEqual(["project:p:b.ts"]);
  b.setDraft("project:p:b.ts", draft("de B, mais"));
  wait();
  expect(stored()).toEqual({ "project:p:b.ts": draft("de B, mais") });
});

test("a edição gravada ou descartada em outra janela chega a esta, menos sobre a que ainda não foi gravada aqui", async () => {
  const [a, b] = [await openWindow(), await openWindow()];
  b.getDraft("x");
  a.setDraft("project:p:a.ts", draft("de A"));
  wait();
  notify();
  expect(b.getDraft("project:p:a.ts")).toEqual(draft("de A"));

  b.setDraft("project:p:b.ts", draft("digitando"));
  a.dropDraft("project:p:a.ts");
  window.dispatchEvent(new Event("pagehide"));
  notify();
  expect(b.getDraft("project:p:a.ts")).toBeUndefined();
  expect(b.getDraft("project:p:b.ts")).toEqual(draft("digitando"));
});

test("sem espaço, o que não foi gravado continua na memória e entra na gravação seguinte", async () => {
  const a = await openWindow();
  const full = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("cheio"); });
  a.setDraft("project:p:a.ts", draft("de A"));
  wait();
  notify();
  expect(a.getDraft("project:p:a.ts")).toEqual(draft("de A"));
  full.mockRestore();
  a.setDraft("project:p:b.ts", draft("outra"));
  wait();
  expect(Object.keys(stored()).sort()).toEqual(["project:p:a.ts", "project:p:b.ts"]);
});
