import { beforeEach, describe, expect, it } from "vitest";
import { tabKeyOf, workbenchTabs } from "./workbench-tabs";

beforeEach(() => {
  localStorage.removeItem("av.workbenchTabs");
  workbenchTabs.reset();
});

describe("workbenchTabs", () => {
  it("normalizes route keys without query or hash", () => {
    expect(tabKeyOf("/")).toBe("/");
    expect(tabKeyOf("/board?view=plan")).toBe("/board");
    expect(tabKeyOf("/tasks/abc-123/")).toBe("/tasks/abc-123");
    expect(tabKeyOf("chat/xyz#top")).toBe("/chat/xyz");
  });

  it("opens tabs on navigation and deduplicates by path while updating search params", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/board?view=work");
    workbenchTabs.syncRoute("/board?view=plan");

    const state = workbenchTabs.get();
    expect(state.tabs.map((t) => t.href)).toEqual(["/", "/tasks/t1", "/board?view=plan"]);
    expect(state.activeKey).toBe("/board");
  });

  it("closes active tab and falls back to neighbor or home", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");

    // Fecha a última (ativa): volta para t1
    expect(workbenchTabs.close("/tasks/t2")).toBe("/tasks/t1");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/", "/tasks/t1"]);

    // Fecha aba inativa: ativa continua a mesma
    expect(workbenchTabs.close("/")).toBeNull();
    expect(workbenchTabs.get().activeKey).toBe("/tasks/t1");

    // Fecha a única aba restante: abre a tela inicial
    expect(workbenchTabs.close("/tasks/t1")).toBe("/");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/"]);

    // Tela inicial sozinha não fecha
    expect(workbenchTabs.close("/")).toBeNull();
  });

  it("keeps pinned tabs first and protects them from close and bulk close", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.syncRoute("/board");

    workbenchTabs.togglePin("/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2", "/", "/tasks/t1", "/board"]);

    // Fixada não fecha sem force
    expect(workbenchTabs.close("/tasks/t2")).toBeNull();
    expect(workbenchTabs.get().tabs).toHaveLength(4);

    // Fechar outras mantém a escolhida e a fixada
    expect(workbenchTabs.closeOthers("/tasks/t1")).toBe("/tasks/t1");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2", "/tasks/t1"]);

    // Fechar todas mantém as fixadas
    expect(workbenchTabs.closeAll()).toBe("/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2"]);
  });

  it("reopens recently closed tabs and supports cycling", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/board?view=plan");

    expect(workbenchTabs.step(1)?.key).toBe("/");
    expect(workbenchTabs.step(-1)?.key).toBe("/tasks/t1");

    workbenchTabs.close("/board");
    const reopened = workbenchTabs.reopenClosed();
    expect(reopened?.href).toBe("/board?view=plan");
    expect(workbenchTabs.get().activeKey).toBe("/board");
  });

  it("reorders tabs within the same pin group only", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.togglePin("/");

    // Não move aba normal para o grupo fixado
    workbenchTabs.move("/tasks/t2", "/");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/", "/tasks/t1", "/tasks/t2"]);

    // Move dentro do mesmo grupo
    workbenchTabs.move("/tasks/t2", "/tasks/t1");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/", "/tasks/t2", "/tasks/t1"]);
  });

  it("persists open tabs excluding ephemeral terminal routes", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/terminals/term-1");

    workbenchTabs.reset();
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/", "/tasks/t1"]);
  });
});
