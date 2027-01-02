import { afterEach, expect, test, vi } from "vitest";
import {
  WORKSPACE_KEY,
  createWorkspaceStore,
  forgetWorkspace,
  openFile,
  openWorkspaceFile,
  readWorkspaces,
  type StoredWorkspace,
  type Workspace,
} from "./task-workspace";

const base: Workspace = { filesOpen: true, message: "", parts: [], tab: "changed", files: [], active: null };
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
        files: [{ path: "a.ts", mode: "view" }, { path: "a.ts", mode: "diff" }, { path: 1 }, { path: "b.ts", mode: "x" }],
        active: "sumiu.ts",
        message: "oi",
        touched: 5,
      },
      b: "lixo",
    },
  });
  expect(Object.keys(read.items)).toEqual(["a"]);
  expect(read.items.a).toMatchObject({
    files: [{ path: "a.ts", mode: "view" }],
    active: null,
    message: "oi",
    touched: 5,
  });
});

test("a gravação mantém as 40 áreas de trabalho mais recentes", () => {
  const store = createWorkspaceStore();
  for (let i = 0; i < 41; i++) {
    vi.setSystemTime(1000 + i);
    store.update(String(i), base, state => state);
  }
  store.flush();
  store.dispose();
  const items = readWorkspaces(JSON.parse(localStorage.getItem(WORKSPACE_KEY)!)).items;
  expect(Object.keys(items)).toHaveLength(40);
  expect(items["0"]).toBeUndefined();
  expect(items["40"]).toBeDefined();
});

test("o store grava com atraso, volta na próxima abertura e esquece tarefas apagadas", () => {
  vi.useFakeTimers();
  const store = createWorkspaceStore();
  store.update("t1", base, (state) => ({ ...state, files: [{ path: "a.ts", mode: "view" }] }));
  expect(localStorage.getItem(WORKSPACE_KEY)).toBeNull();
  vi.advanceTimersByTime(500);
  const again = createWorkspaceStore();
  expect(again.get("t1")?.files).toEqual([{ path: "a.ts", mode: "view" }]);

  forgetWorkspace("t1");
  store.flush();
  again.flush();
  expect(createWorkspaceStore().get("t1")).toBeUndefined();
  store.dispose();
  again.dispose();
});

test("abrir na linha: a aba guarda o pedido, e a linha não volta do armazenamento", () => {
  const opened = openFile(base, "src/A.java", "view", 42);
  expect(opened.files).toEqual([{ path: "src/A.java", mode: "view", goto: { line: 42, at: expect.any(Number) } }]);
  expect(opened.active).toBe("src/A.java");
  expect(openFile(opened, "src/A.java", "diff").files).toEqual([{ path: "src/A.java", mode: "diff" }]);
  const stored = readWorkspaces({ v: 1, items: { k: { ...item(1), files: opened.files, active: "src/A.java" } } });
  expect(stored.items.k.files).toEqual([{ path: "src/A.java", mode: "view" }]);

  const store = createWorkspaceStore();
  openWorkspaceFile(store, "editor:p1", "api/src/main/java/com/x/A.java", "view", 7);
  expect(store.get("editor:p1")).toMatchObject({
    active: "api/src/main/java/com/x/A.java",
    files: [{ path: "api/src/main/java/com/x/A.java", mode: "view", goto: { line: 7 } }],
  });
  store.dispose();
});
