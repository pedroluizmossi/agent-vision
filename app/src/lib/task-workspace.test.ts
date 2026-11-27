import { afterEach, expect, test, vi } from "vitest";
import {
  WORKSPACE_KEY,
  createWorkspaceStore,
  forgetWorkspace,
  openFile,
  openProjectFile,
  packWorkspaces,
  readWorkspaces,
  type StoredWorkspace,
  type Workspace,
} from "./task-workspace";

const base: Workspace = { filesOpen: true, message: "", tab: "changed", files: [], active: null, drafts: {} };
const item = (touched: number, extra: Partial<Workspace> = {}): StoredWorkspace => ({ ...base, ...extra, touched });

afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
});

test("a leitura ignora lixo, versão desconhecida e campos inválidos", () => {
  expect(readWorkspaces("lixo").items).toEqual({});
  expect(readWorkspaces({ v: 2, items: { a: item(1) } }).items).toEqual({});
  const read = readWorkspaces({
    v: 1,
    items: {
      a: {
        files: [{ path: "a.ts", mode: "edit" }, { path: "a.ts", mode: "diff" }, { path: 1 }, { path: "b.ts", mode: "x" }],
        active: "sumiu.ts",
        drafts: { "a.ts": { text: "x", revision: "r1" }, "c.ts": { text: 2 } },
        message: "oi",
        touched: 5,
      },
      b: "lixo",
    },
  });
  expect(Object.keys(read.items)).toEqual(["a"]);
  expect(read.items.a).toMatchObject({
    files: [{ path: "a.ts", mode: "edit" }],
    active: null,
    drafts: { "a.ts": { text: "x", revision: "r1" } },
    message: "oi",
    touched: 5,
  });
});

test("o limite de quantidade descarta primeiro os antigos sem rascunho, nunca os com rascunho", () => {
  const draft = { "x.ts": { text: "edição", revision: "r" } };
  const { stored, volatile } = packWorkspaces(
    { velho: item(1, { drafts: draft }), meio: item(2), novo: item(3), maisNovo: item(4) },
    { items: 2, draftChars: 100, totalChars: 100 },
  );
  expect(Object.keys(stored.items).sort()).toEqual(["maisNovo", "novo", "velho"]);
  expect(volatile.size).toBe(0);
});

test("rascunhos grandes demais ou além da cota ficam só na memória", () => {
  const { stored, volatile } = packWorkspaces(
    {
      a: item(3, { drafts: { "grande.ts": { text: "x".repeat(20), revision: "r" }, "ok.ts": { text: "x".repeat(8), revision: "r" } } }),
      b: item(2, { drafts: { "cota.ts": { text: "x".repeat(5), revision: "r" } } }),
    },
    { items: 10, draftChars: 10, totalChars: 12 },
  );
  expect(Object.keys(stored.items.a!.drafts)).toEqual(["ok.ts"]);
  expect(stored.items.b!.drafts).toEqual({});
  expect([...volatile].sort()).toEqual(["a\ngrande.ts", "b\ncota.ts"]);
});

test("o store grava com atraso, volta na próxima abertura e esquece tarefas apagadas", () => {
  vi.useFakeTimers();
  const store = createWorkspaceStore();
  store.update("t1", base, (state) => ({ ...state, files: [{ path: "a.ts", mode: "edit" }], drafts: { "a.ts": { text: "novo", revision: "r1" } } }));
  expect(localStorage.getItem(WORKSPACE_KEY)).toBeNull();
  vi.advanceTimersByTime(500);
  const again = createWorkspaceStore();
  expect(again.get("t1")?.drafts).toEqual({ "a.ts": { text: "novo", revision: "r1" } });
  expect(again.drafts()).toEqual([{ key: "t1", path: "a.ts", draft: { text: "novo", revision: "r1" } }]);

  forgetWorkspace("t1");
  store.flush();
  again.flush();
  expect(createWorkspaceStore().get("t1")).toBeUndefined();
  store.dispose();
  again.dispose();
});

test("abrir na linha: a aba guarda o pedido, e a linha não volta do armazenamento", () => {
  const opened = openFile(base, "src/A.java", "edit", 42);
  expect(opened.files).toEqual([{ path: "src/A.java", mode: "edit", goto: { line: 42, at: expect.any(Number) } }]);
  expect(opened.active).toBe("src/A.java");
  expect(openFile(opened, "src/A.java", "diff").files).toEqual([{ path: "src/A.java", mode: "diff" }]);
  const stored = readWorkspaces({ v: 1, items: { k: { ...item(1), files: opened.files, active: "src/A.java" } } });
  expect(stored.items.k.files).toEqual([{ path: "src/A.java", mode: "edit" }]);

  const store = createWorkspaceStore();
  openProjectFile(store, "p1", "api/src/main/java/com/x/A.java", 7);
  expect(store.get("project:p1")).toMatchObject({
    active: "api/src/main/java/com/x/A.java",
    files: [{ path: "api/src/main/java/com/x/A.java", mode: "edit", goto: { line: 7 } }],
  });
  store.dispose();
});
