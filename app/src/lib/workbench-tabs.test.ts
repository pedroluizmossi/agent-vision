import { beforeEach, describe, expect, it } from "vitest";
import { canShiftGroup, canSplit, tabKeyOf, visibleTabs, workbenchTabs } from "./workbench-tabs";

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

  it("ignores primary nav routes and deduplicates item tabs while updating search params", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/usage");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/board/p1?view=work");
    workbenchTabs.syncRoute("/board/p1?view=plan");

    const state = workbenchTabs.get();
    expect(state.tabs.map((t) => t.href)).toEqual(["/tasks/t1", "/board/p1?view=plan"]);
    expect(state.activeKey).toBe("/board/p1");

    // Voltar para uma tela principal mantém as abas de itens abertas, sem nenhuma ativa
    workbenchTabs.syncRoute("/orchestration");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t1", "/board/p1"]);
    expect(workbenchTabs.get().activeKey).toBeNull();
  });

  it("closes active tab and falls back to neighbor or home", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.syncRoute("/chat/c1");

    // Fecha a última (ativa): volta para t2
    expect(workbenchTabs.close("/chat/c1")).toBe("/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t1", "/tasks/t2"]);

    // Fecha aba inativa: ativa continua a mesma
    expect(workbenchTabs.close("/tasks/t1")).toBeNull();
    expect(workbenchTabs.get().activeKey).toBe("/tasks/t2");

    // Fecha a única aba restante: volta para a tela inicial sem deixar aba vazia
    expect(workbenchTabs.close("/tasks/t2")).toBe("/");
    expect(workbenchTabs.get().tabs).toEqual([]);
    expect(workbenchTabs.get().activeKey).toBeNull();
  });

  it("keeps pinned tabs first and protects them from close and bulk close", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.syncRoute("/chat/c1");

    workbenchTabs.togglePin("/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2", "/tasks/t1", "/chat/c1"]);

    // Fixada não fecha sem force
    expect(workbenchTabs.close("/tasks/t2")).toBeNull();
    expect(workbenchTabs.get().tabs).toHaveLength(3);

    // Fechar outras mantém a escolhida e a fixada
    expect(workbenchTabs.closeOthers("/tasks/t1")).toBe("/tasks/t1");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2", "/tasks/t1"]);

    // Fechar todas mantém as fixadas
    expect(workbenchTabs.closeAll()).toBe("/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t2"]);
  });

  it("does not leave a screen without an active tab when closing in bulk", () => {
    const open = () => {
      workbenchTabs.reset();
      for (const href of ["/tasks/t1", "/tasks/t2", "/tasks/t3"]) workbenchTabs.syncRoute(href);
      workbenchTabs.togglePin("/tasks/t1");
      workbenchTabs.syncRoute("/orchestration");
    };
    for (const close of [
      () => workbenchTabs.closeAll(),
      () => workbenchTabs.closeOthers("/tasks/t2"),
      () => workbenchTabs.closeRight("/tasks/t1"),
    ]) {
      open();
      expect(close()).toBeNull();
      expect(workbenchTabs.get().activeKey).toBeNull();
      expect(workbenchTabs.get().tabs.length).toBeLessThan(3);
    }
  });

  it("reopens recently closed tabs and supports cycling", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.syncRoute("/board/p1?view=plan");

    expect(workbenchTabs.step(1)?.key).toBe("/tasks/t1");
    expect(workbenchTabs.step(-1)?.key).toBe("/tasks/t2");

    workbenchTabs.close("/board/p1");
    const reopened = workbenchTabs.reopenClosed();
    expect(reopened?.href).toBe("/board/p1?view=plan");
    expect(workbenchTabs.get().activeKey).toBe("/board/p1");
  });

  it("sem aba ativa, a próxima é a primeira e a anterior é a última", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/board");
    expect(workbenchTabs.step(1)?.key).toBe("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    expect(workbenchTabs.step(1)?.key).toBe("/tasks/t1");
    workbenchTabs.syncRoute("/board");
    expect([workbenchTabs.step(1)?.key, workbenchTabs.step(-1)?.key]).toEqual(["/tasks/t1", "/tasks/t2"]);
  });

  it("reorders tabs within the same pin group only", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");
    workbenchTabs.syncRoute("/tasks/t3");
    workbenchTabs.togglePin("/tasks/t1");

    // Não move aba normal para o grupo fixado
    workbenchTabs.move("/tasks/t3", "/tasks/t1");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t1", "/tasks/t2", "/tasks/t3"]);

    // Move dentro do mesmo grupo
    workbenchTabs.move("/tasks/t3", "/tasks/t2");
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t1", "/tasks/t3", "/tasks/t2"]);
  });

  it("persists open tabs excluding ephemeral terminal routes and primary nav routes", () => {
    workbenchTabs.syncRoute("/");
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/terminals/term-1");

    workbenchTabs.reset();
    expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/tasks/t1"]);
  });

  it("opens and closes split view on a secondary tab and clears it when closed or activated", () => {
    workbenchTabs.syncRoute("/tasks/t1");
    workbenchTabs.syncRoute("/tasks/t2");

    // Não abre split na própria aba ativa
    workbenchTabs.openSplit("/tasks/t2");
    expect(workbenchTabs.get().splitKey).toBeNull();

    // Abre t1 ao lado de t2
    workbenchTabs.openSplit("/tasks/t1");
    expect(workbenchTabs.get().splitKey).toBe("/tasks/t1");

    // Ativar t1 fecha a divisão (evita duplicar a mesma aba nos dois lados)
    workbenchTabs.syncRoute("/tasks/t1");
    expect(workbenchTabs.get().splitKey).toBeNull();

    // Reabre split em t2 e fecha t2: limpa splitKey
    workbenchTabs.openSplit("/tasks/t2");
    expect(workbenchTabs.get().splitKey).toBe("/tasks/t2");
    workbenchTabs.close("/tasks/t2");
    expect(workbenchTabs.get().splitKey).toBeNull();
  });
});

it("mantém posição e fixação ao trocar entre chat e tarefa, inclusive ao reabrir", () => {
  workbenchTabs.syncRoute("/chat/a");
  workbenchTabs.close("/chat/a");
  workbenchTabs.syncRoute("/tasks/a");
  workbenchTabs.togglePin("/tasks/a");
  workbenchTabs.syncRoute("/tasks/b");
  workbenchTabs.openSplit("/tasks/a");
  workbenchTabs.syncRoute("/chat/a?x=1");
  expect(workbenchTabs.get()).toMatchObject({
    activeKey: "/chat/a", splitKey: null,
    tabs: [{ key: "/chat/a", href: "/chat/a?x=1", pinned: true }, { key: "/tasks/b" }],
  });
  workbenchTabs.syncRoute("/tasks/a");
  expect(workbenchTabs.reopenClosed()?.key).toBe("/tasks/a");
  expect(workbenchTabs.get().tabs).toHaveLength(2);
});

it("restaura uma única aba com a rota ativa e a fixação de duplicatas antigas", () => {
  localStorage.setItem("av.workbenchTabs", JSON.stringify({
    tabs: [{ href: "/tasks/a", pinned: true }, { href: "/chat/a" }], activeKey: "/chat/a", splitKey: "/tasks/a",
  }));
  expect(workbenchTabs.get()).toMatchObject({
    activeKey: "/chat/a", splitKey: null, tabs: [{ key: "/chat/a", pinned: true }],
  });
});

it("a aba ativa muda de endereço no mesmo lugar, sem duplicar a que já está aberta", () => {
  workbenchTabs.syncRoute("/sessions/codex/s1");
  workbenchTabs.syncRoute("/tasks/b");
  // Só a ativa muda: a sessão que não está à frente fica como está.
  workbenchTabs.replaceActive("/sessions/codex/s1", "/chat/a");
  expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/sessions/codex/s1", "/tasks/b"]);
  workbenchTabs.syncRoute("/sessions/codex/s1");
  workbenchTabs.replaceActive("/sessions/codex/s1", "/chat/a");
  expect(workbenchTabs.get()).toMatchObject({ activeKey: "/chat/a", tabs: [{ key: "/chat/a" }, { key: "/tasks/b" }] });
  workbenchTabs.replaceActive("/chat/a", "/tasks/b");
  expect(workbenchTabs.get().tabs.map((t) => t.key)).toEqual(["/chat/a", "/tasks/b"]);
});

it("a aba solta ao lado abre ali, e a da visão principal cede o lugar", () => {
  for (const id of ["a", "b", "c"]) workbenchTabs.syncRoute(`/tasks/${id}`);
  const view = () => [workbenchTabs.get().activeKey, workbenchTabs.get().splitKey];
  expect(workbenchTabs.splitWith("/tasks/a")).toBeNull();
  expect(view()).toEqual(["/tasks/c", "/tasks/a"]);
  // Soltar de novo não fecha, ao contrário do item do menu.
  workbenchTabs.splitWith("/tasks/a");
  expect(view()).toEqual(["/tasks/c", "/tasks/a"]);
  // A principal troca com a que estava ao lado.
  expect(workbenchTabs.splitWith("/tasks/c")).toBe("/tasks/a");
  expect(view()).toEqual(["/tasks/a", "/tasks/c"]);
  // Sem divisão, a vizinha assume; sozinha, não há o que dividir.
  workbenchTabs.closeSplit();
  expect(workbenchTabs.splitWith("/tasks/a")).toBe("/tasks/b");
  workbenchTabs.close("/tasks/a");
  workbenchTabs.close("/tasks/c");
  expect(workbenchTabs.splitWith("/tasks/b")).toBe(false);
});

it("mover pelo teclado troca com a vizinha do mesmo grupo e para na ponta", () => {
  for (const id of ["a", "b", "c"]) workbenchTabs.syncRoute(`/tasks/${id}`);
  workbenchTabs.togglePin("/tasks/a");
  const order = () => workbenchTabs.get().tabs.map((tab) => tab.key.slice(-1)).join("");
  expect([workbenchTabs.shift("/tasks/b", -1), order()]).toEqual([false, "abc"]);
  expect([workbenchTabs.shift("/tasks/b", 1), order()]).toEqual([true, "acb"]);
  expect([workbenchTabs.shift("/tasks/b", 1), order()]).toEqual([false, "acb"]);
});

it("só o que o painel ao lado sabe mostrar pode ir para ele", () => {
  expect(["/tasks/a", "/chat/a", "/projects/a", "/board/a", "/sessions/codex/a"].every(canSplit)).toBe(true);
  expect(["/terminals/a", "/projects/a/conversation", "/workflows/a", "/sessions", "/plugins/a/b"].some(canSplit)).toBe(false);
});

it("no teto de abas, a do painel dividido e as fixadas ficam", () => {
  for (let i = 0; i < 30; i++) workbenchTabs.syncRoute(`/tasks/t${i}`);
  workbenchTabs.openSplit("/tasks/t0");
  workbenchTabs.syncRoute("/tasks/nova");
  expect(workbenchTabs.get().tabs.map((t) => t.key).slice(0, 2)).toEqual(["/tasks/t0", "/tasks/t2"]);
  expect(workbenchTabs.get().splitKey).toBe("/tasks/t0");

  // Reabrir a fechada também respeita o teto, e a fixada volta com o app.
  workbenchTabs.closeSplit();
  workbenchTabs.togglePin("/tasks/t0");
  workbenchTabs.close("/tasks/t5");
  workbenchTabs.syncRoute("/tasks/outra");
  workbenchTabs.reopenClosed();
  expect(workbenchTabs.get().tabs).toHaveLength(30);
  workbenchTabs.reset();
  expect(workbenchTabs.get().tabs[0]).toMatchObject({ key: "/tasks/t0", pinned: true });
});

describe("grupos", () => {
  const open = (ids: string) => { for (const id of ids) workbenchTabs.syncRoute(`/tasks/${id}`); };
  const key = (id: string) => `/tasks/${id}`;
  /** As abas na ordem, com as de cada grupo entre parênteses. */
  const bar = () => {
    let out = "", now: string | undefined;
    for (const tab of [...workbenchTabs.get().tabs, { key: "", group: undefined }]) {
      if (tab.group !== now) out += (now ? ")" : "") + (tab.group ? "(" : "");
      now = tab.group;
      out += tab.key.slice(-1);
    }
    return out;
  };
  const shown = () => visibleTabs(workbenchTabs.get()).map((tab) => tab.key.slice(-1)).join("");

  it("as abas de um grupo ficam juntas ao entrar, sair e virar outro grupo", () => {
    open("abcd");
    const first = workbenchTabs.createGroup(key("a"))!;
    workbenchTabs.setGroup(key("c"), first);
    expect(bar()).toBe("(ac)bd");
    workbenchTabs.setGroup(key("a"), null);
    expect(bar()).toBe("(c)abd");
    workbenchTabs.setGroup(key("d"), first);
    workbenchTabs.createGroup(key("c"));
    expect(bar()).toBe("(d)(c)ab");
    expect(new Set(workbenchTabs.get().groups.map((g) => g.color)).size).toBe(2);
    // Sem abas, o grupo deixa de existir.
    workbenchTabs.setGroup(key("d"), null);
    expect(workbenchTabs.get().groups).toHaveLength(1);
  });

  it("arrastar para o meio de um grupo entra nele, e para longe sai", () => {
    open("abcd");
    const id = workbenchTabs.createGroup(key("a"))!;
    workbenchTabs.setGroup(key("b"), id);
    workbenchTabs.move(key("d"), key("b"));
    expect(bar()).toBe("(adb)c");
    workbenchTabs.move(key("a"), key("d"));
    expect(bar()).toBe("(dab)c");
    workbenchTabs.move(key("d"), key("c"));
    expect(bar()).toBe("(ab)cd");
    // Sozinha no grupo, a aba o leva junto.
    workbenchTabs.setGroup(key("a"), null);
    workbenchTabs.move(key("b"), key("d"));
    expect(bar()).toBe("acd(b)");
  });

  it("a aba solta fica no lugar e no grupo que o arraste mostrou, sem partir um grupo recolhido", () => {
    open("abcd");
    const id = workbenchTabs.createGroup(key("a"))!;
    const chip = (collapsed: boolean) => ({ chip: id, collapsed, color: "" });
    workbenchTabs.drop(key("b"), { after: { tab: key("a"), group: id }, group: id });
    expect(bar()).toBe("(ab)cd");
    workbenchTabs.drop(key("d"), { after: chip(false), group: id });
    expect(bar()).toBe("(dab)c");
    workbenchTabs.drop(key("d"), { after: null, group: undefined });
    expect(bar()).toBe("d(ab)c");
    workbenchTabs.drop(key("d"), { after: chip(true), group: undefined });
    expect(bar()).toBe("(ab)dc");
    workbenchTabs.drop(key("c"), { after: chip(true), group: id });
    expect(bar()).toBe("(abc)d");
    // Depois da aba à vista de um grupo recolhido, mas fora dele.
    workbenchTabs.drop(key("d"), { after: { tab: key("a"), group: id }, group: undefined });
    expect(bar()).toBe("(abc)d");
    workbenchTabs.setGroup(key("b"), null);
    workbenchTabs.setGroup(key("c"), null);
    workbenchTabs.drop(key("a"), { after: chip(false), group: undefined });
    expect([bar(), workbenchTabs.get().groups]).toEqual(["acbd", []]);
  });

  it("fixar tira do grupo, e agrupar desafixa", () => {
    open("ab");
    workbenchTabs.createGroup(key("b"));
    workbenchTabs.togglePin(key("b"));
    expect(workbenchTabs.get()).toMatchObject({ groups: [], tabs: [{ key: key("b"), pinned: true }, { key: key("a") }] });
    workbenchTabs.createGroup(key("b"));
    expect(workbenchTabs.get().tabs.some((tab) => tab.pinned)).toBe(false);
  });

  it("recolhido, o grupo só mostra a aba da tela, e os atalhos e o fechar pulam as escondidas", () => {
    open("abcd");
    const id = workbenchTabs.createGroup(key("a"))!;
    workbenchTabs.setGroup(key("b"), id);
    workbenchTabs.updateGroup(id, { collapsed: true });
    expect(shown()).toBe("cd");
    expect(workbenchTabs.step(1)?.key).toBe(key("c"));
    workbenchTabs.syncRoute(key("b"));
    expect(shown()).toBe("bcd");
    expect(workbenchTabs.close(key("b"))).toBe(key("c"));
  });

  it("mover uma aba passa por um grupo recolhido inteiro, e a que está à vista nele o leva junto", () => {
    open("abcde");
    const id = workbenchTabs.createGroup(key("b"))!;
    workbenchTabs.setGroup(key("c"), id);
    workbenchTabs.setGroup(key("d"), id);
    workbenchTabs.syncRoute(key("c"));
    workbenchTabs.updateGroup(id, { collapsed: true });
    expect([bar(), shown()]).toEqual(["a(bcd)e", "ace"]);
    workbenchTabs.shift(key("a"), 1);
    expect([bar(), shown()]).toEqual(["(bcd)ae", "cae"]);
    workbenchTabs.shift(key("a"), -1);
    expect(bar()).toBe("a(bcd)e");
    workbenchTabs.shift(key("e"), -1);
    expect(bar()).toBe("ae(bcd)");
    workbenchTabs.shift(key("c"), -1);
    expect(bar()).toBe("a(bcd)e");
  });

  it("no teto, sai antes a aba fora de grupos, e a que saiu dá para reabrir", () => {
    for (let i = 0; i < 30; i++) workbenchTabs.syncRoute(`/tasks/t${i}`);
    const id = workbenchTabs.createGroup("/tasks/t0")!;
    workbenchTabs.updateGroup(id, { collapsed: true });
    workbenchTabs.syncRoute("/tasks/nova");
    const keys = () => workbenchTabs.get().tabs.map((tab) => tab.key);
    expect([keys().includes("/tasks/t0"), keys().includes("/tasks/t1")]).toEqual([true, false]);
    expect(workbenchTabs.reopenClosed()?.key).toBe("/tasks/t1");
  });

  it("o grupo anda inteiro, troca com outro grupo e não passa das fixadas", () => {
    open("abcde");
    workbenchTabs.togglePin(key("a"));
    const first = workbenchTabs.createGroup(key("b"))!;
    workbenchTabs.setGroup(key("c"), first);
    const second = workbenchTabs.createGroup(key("d"))!;
    workbenchTabs.setGroup(key("e"), second);
    workbenchTabs.shiftGroup(first, 1);
    expect(bar()).toBe("a(de)(bc)");
    expect([canShiftGroup(workbenchTabs.get().tabs, second, -1), canShiftGroup(workbenchTabs.get().tabs, first, 1)]).toEqual([false, false]);
    workbenchTabs.ungroup(second);
    expect(bar()).toBe("ade(bc)");
    workbenchTabs.moveGroup(first, 0);
    expect(bar()).toBe("a(bc)de");
    workbenchTabs.moveGroup(first, 3);
    expect(bar()).toBe("a(bc)de");
  });

  it("fechar o grupo leva à vizinha, e reabrir devolve as abas a ele", () => {
    open("abc");
    const id = workbenchTabs.createGroup(key("b"))!;
    workbenchTabs.setGroup(key("c"), id);
    workbenchTabs.updateGroup(id, { title: "Loja" });
    expect(workbenchTabs.closeGroup(id)).toBe(key("a"));
    expect(bar()).toBe("a");
    workbenchTabs.reopenClosed();
    workbenchTabs.reopenClosed();
    expect(bar()).toBe("a(cb)");
    expect(workbenchTabs.get().groups).toMatchObject([{ id, title: "Loja" }]);
    workbenchTabs.ungroup(id);
    expect(bar()).toBe("acb");
  });

  it("volta com o app, e o que está gravado errado não parte um grupo em dois", () => {
    open("abc");
    const id = workbenchTabs.createGroup(key("a"))!;
    workbenchTabs.updateGroup(id, { title: "Loja", color: "pink", collapsed: true });
    workbenchTabs.reset();
    expect(workbenchTabs.get().groups).toEqual([{ id, title: "Loja", color: "pink", collapsed: true }]);
    localStorage.setItem("av.workbenchTabs", JSON.stringify({
      tabs: [{ href: "/tasks/a", group: "g" }, { href: "/tasks/b", group: "sumiu" }, { href: "/tasks/c", group: "g" }],
      groups: [{ id: "g", title: 1, color: "roxo" }, { id: "vazio", title: "x", color: "blue" }, null],
    }));
    workbenchTabs.reset();
    expect(bar()).toBe("(ac)b");
    expect(workbenchTabs.get().groups).toEqual([{ id: "g", title: "", color: "neutral" }]);
  });
});
