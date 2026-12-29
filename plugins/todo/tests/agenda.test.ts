import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agenda, day, Invalid, type Values, type View } from "../database.ts";
import { catalog, invoke } from "../tools.ts";
import { render } from "../views.ts";

function firstId(panel: ReturnType<typeof render>) {
  const first = panel.blocks[0];
  assert.ok("id" in first);
  return first.id;
}

const now = new Date(2026, 11, 31, 23, 59);
const today = "2026-12-31";
const draft = { title: "Revisar documentação", due: today, priority: "normal" };

function setup(t: TestContext) {
  const db = new Agenda(":memory:");
  t.after(() => db.close());
  const list = (view: View, query = "", completed = true) => db.list({ view, query, page: 0 }, today, completed).rows;
  const act = (id: string, values: Values = {}) => render(db, {}, { id: "agenda", interaction: { id, values } }, now);
  return { db, list, act };
}

test("persiste o vínculo, a edição e a conclusão após reiniciar", () => {
  const dir = mkdtempSync(join(tmpdir(), "av-todo-"));
  const path = join(dir, "todo.db");
  try {
    const db = new Agenda(path);
    const id = db.save(draft, undefined, "tarefa").id;
    db.save({ ...draft, title: "Revisão final" }, id);
    db.check(id, true);
    db.close();
    const reopened = new Agenda(path);
    try {
      assert.equal(reopened.get(id).task, "tarefa");
      assert.equal(reopened.get(id).title, "Revisão final");
      assert.deepEqual({ ...reopened.stats(today) }, { pending: 0, total: 1, finished: 1 });
    } finally { reopened.close(); }
  } finally { rmSync(dir, { recursive: true }); }
});

test("usa a data local, separa itens sem data e adia na virada do ano", (t) => {
  const { db, list } = setup(t);
  assert.equal(day(now), today);
  const old = db.save({ ...draft, due: "2026-12-30" });
  const current = db.save(draft);
  db.save({ ...draft, due: "" });
  assert.deepEqual(list("late"), [old]);
  assert.deepEqual(list("today"), [current]);
  assert.equal(list("all").length, 3);
  db.check(old.id, true);
  assert.equal(list("late").length, 0);
  db.postpone(old.id, now);
  assert.equal(list("next")[0].due, "2027-01-01");
  assert.equal(list("pending").length, 3);
  db.check(current.id, true);
  assert.equal(list("today", "", false).length, 0);
  assert.equal(list("done", "", false).length, 1);
  db.check(current.id, false);
  assert.equal(list("done").length, 0);
});

test("ordena por prioridade e pesquisa texto literal sem distinguir caixa e acentos", (t) => {
  const { db, list } = setup(t);
  db.save({ ...draft, priority: "low" });
  db.save({ ...draft, description: "50% pronto", tags: "PR, #PR, CI", category: "Código" });
  db.save({ ...draft, priority: "high" });
  assert.deepEqual(list("all", "DOCUMENTACAO").map((r) => r.priority), ["high", "normal", "low"]);
  assert.equal(list("all", "codigo")[0].tags, "PR, CI");
  assert.equal(list("all", "%").length, 1);
  assert.equal(list("all", "' OR 1=1").length, 0);
});

test("recusa entrada inválida sem alterar o banco", (t) => {
  const { db, list } = setup(t);
  for (const change of [{ title: "  " }, { title: "ã".repeat(65) }, { priority: "constructor" }, { due: "2026-02-29" }]) {
    assert.throws(() => db.save({ ...draft, ...change }), Invalid);
  }
  assert.equal(list("all").length, 0);
});

test("título comprido no campo rápido volta num formulário, e limpar o prazo leva o horário", (t) => {
  const { db, act } = setup(t);
  const title = "ção ".repeat(40).trim();
  const refused = act("quick_today_0_", { title });
  assert.match(refused.text, /128 bytes/);
  const [form] = refused.blocks;
  assert.ok(form.type === "form");
  assert.equal(form.inputs[0].value, title);
  act(form.id, { ...draft, title: "Curto" });
  assert.equal(db.list({ view: "today", query: "", page: 0 }, today, true).rows[0].title, "Curto");

  const config = { allow_read: true, allow_write: true };
  db.save({ ...draft, clock: "09:00" }, 1);
  assert.equal(invoke(db, config, "update", { id: 1, due: "" }, { autonomy: "full" }, now).isError, undefined);
  assert.deepEqual([db.get(1).due, db.get(1).clock], ["", ""]);
});

test("mantém a pesquisa ao editar e só exclui com confirmação", (t) => {
  const { db, list, act } = setup(t);
  const item = String(db.save(draft).id);
  db.save({ ...draft, title: "Outro" });
  const filtered = act("search_all", { query: "revisar" });
  const listId = String(filtered.blocks.find((b) => b.type === "list")?.id);
  const edit = act(listId, { item, action: "edit" });
  const saved = act(firstId(edit), { ...draft, description: "**Importante**" });
  assert.match(JSON.stringify(saved.blocks), /revisar/);
  assert.doesNotMatch(JSON.stringify(saved.blocks), /Outro/);
  assert.match(JSON.stringify(act(listId, { item, action: "open" })), /\*\*Importante\*\*/);
  const confirm = act(listId, { item, action: "remove" });
  assert.equal(list("all").length, 2);
  act(firstId(confirm));
  assert.equal(list("all").length, 1);
});

test("pagina, preserva o progresso global e permite esconder o contador", (t) => {
  const { db, act } = setup(t);
  for (let i = 0; i < 21; i++) db.save({ ...draft, title: "Item " + i });
  db.check(1, true);
  const first = render(db, { badge: false }, { id: "agenda" }, now);
  assert.ok(!("badge" in first) || first.badge === undefined);
  assert.match(JSON.stringify(first.blocks), /1 de 21/);
  const next = first.blocks.find((b) => "label" in b && b.label === "Próxima página");
  assert.ok(next && "id" in next);
  const second = act(String(next.id));
  assert.match(JSON.stringify(second.blocks), /Página 2 de 2/);
  assert.ok("badge" in second && second.badge === 20);
});

test("captura pela tarefa só grava após o envio e aplica a prioridade escolhida", (t) => {
  const { db, list } = setup(t);
  const params = { id: "review", task_id: "12345678-1234-1234-1234-123456789abc" };
  const capture = render(db, { priority: "low" }, params, now);
  assert.equal(list("all").length, 0);
  assert.match(JSON.stringify(capture.blocks), /"value":"low"/);
  render(db, {}, { ...params, interaction: { id: firstId(capture), values: draft } }, now);
  assert.equal(list("all")[0].task, params.task_id);
});

test("MCP exige opt-in, valida a autonomia e não permite trocar vínculos", (t) => {
  const { db } = setup(t);
  const read = { allow_read: true };
  const write = { ...read, allow_write: true };
  const agent = { autonomy: "edit" };
  assert.equal(catalog({}).length, 0);
  assert.equal(catalog(read).length, 3);
  assert.equal(catalog(write).length, 6);
  assert.ok(invoke(db, {}, "today", {}, agent).isError);
  assert.ok(invoke(db, read, "create", draft, agent).isError);
  assert.ok(invoke(db, write, "create", draft, { autonomy: "read_only" }).isError);
  assert.ok(invoke(db, write, "create", draft, { ...agent, config: { allow_write: false } }).isError);
  assert.equal(invoke(db, write, "create", draft, agent).isError, undefined);
  assert.ok(invoke(db, write, "update", { id: 1, project: "aa" }, agent).isError);
  invoke(db, write, "update", { id: 1, description: "Rascunho" }, agent);
  for (const [name, args] of [["today", {}], ["list", {}], ["search", { query: "rascunho" }]] as const) {
    assert.match(String(invoke(db, read, name, args, agent, now).content[0].text), /Rascunho/);
  }
  invoke(db, write, "complete", { id: 1 }, agent);
  assert.equal(db.get(1).done, 1);
});

test("vínculo, evento repetido e conclusão desfeita", (t) => {
  const { db, act } = setup(t);
  const id = db.save(draft).id;
  const task = "abcdefab-1234-1234-1234-123456789abc";
  act("linked_today_0__1", { task });
  db.finish(task, 7);
  assert.equal(db.get(id).done, 1);
  act("undo_today_0__1");
  db.finish(task, 7);
  assert.equal(db.get(id).done, 0);
  db.finish(task, 8);
  assert.equal(db.get(id).done, 1);
});

test("duplica a checklist sem o vínculo e restaura uma exclusão", (t) => {
  const { db, act } = setup(t);
  db.save(draft, undefined, "tarefa");
  act("child_today_0__1", { title: "Validar" });
  act("children_today_0__1", { item: "2", checked: "true" });
  assert.equal(db.children(1)[0].done, 1);
  act("normal_today_0_", { item: "1", action: "copy" });
  assert.equal(db.get(3).task, "");
  assert.equal(db.children(3)[0].done, 0);
  act("delete_today_0__1");
  assert.throws(() => db.get(2), Invalid);
  act("restore_today_0__1");
  assert.equal(db.get(2).title, "Validar");
  assert.equal(db.stats(today).total, 2);
});

test("filtra por horário, adia sete dias e troca de aba", (t) => {
  const { db, act } = setup(t);
  db.save({ ...draft, clock: "12:00" });
  assert.throws(() => db.save({ ...draft, clock: "24:00" }), Invalid);
  const late = act("tabs_today_0_", { value: "late" });
  assert.match(JSON.stringify(late.blocks), /Atrasado · Hoje/);
  act("normal_today_0_", { item: "1", action: "week" });
  assert.equal(db.get(1).due, "2027-01-07");
  act("reschedule_today_0__1", { due: "2027-02-01", clock: "15:00" });
  assert.equal(db.get(1).clock, "15:00");
});

test("migra o banco da versão 0.1 sem perder itens, datas e vínculos", async () => {
  const { DatabaseSync } = await import("node:sqlite");
  const dir = mkdtempSync(join(tmpdir(), "av-migration-"));
  try {
    const path = join(dir, "todo.db");
    const old = new DatabaseSync(path);
    old.exec(`CREATE TABLE todo (
      id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT, description TEXT, priority TEXT, due TEXT,
      category TEXT, tags TEXT, task TEXT, done INTEGER DEFAULT 0
    ) STRICT;
    INSERT INTO todo VALUES(5,'Conferir','Descrição','low','2026-12-31','Pessoal','PR','tarefa',1);`);
    old.close();
    const migrated = new Agenda(path);
    try {
      const row = migrated.get(5);
      assert.equal(row.task, "tarefa");
      assert.equal(row.due, today);
      assert.equal(row.clock, "");
      assert.equal(row.done, 1);
      assert.equal(migrated.save(draft).id, 6);
    } finally { migrated.close(); }
  } finally { rmSync(dir, { recursive: true }); }
});

test("cartão do Início limita a lista, conta atrasos e alterna a conclusão", (t) => {
  const { db } = setup(t);
  db.save({ ...draft, due: "2026-12-30" });
  for (let i = 0; i < 6; i++) db.save(draft);
  const home = { id: "today", surface: "dashboard" } as const;
  const panel = render(db, {}, home, now);
  assert.match(panel.text, /Atrasados · 1/);
  const rows = panel.blocks.find((b) => b.type === "list")!;
  assert.equal(rows.items.length, 5);
  for (const checked of ["true", "false"]) {
    const interaction = { id: rows.id, values: { item: rows.items[0].id, checked } };
    const progress = render(db, {}, { ...home, interaction }, now).blocks.find((b) => b.type === "progress")!;
    assert.equal(progress.value, Number(checked === "true"));
    assert.equal(progress.max, 6);
  }
});

test("chat filtra por projeto e vínculo, captura mensagem e só vincula a delegação confirmada", (t) => {
  const { db } = setup(t);
  const project_id = "11111111-1111-4111-8111-111111111111";
  const task_id = "22222222-2222-4222-8222-222222222222";
  const chat = { id: "conversation", surface: "chat", project_id, task_id } as const;
  const act = (id: string, values: Values, delegate = false) =>
    render(db, { delegate }, { ...chat, interaction: { id, values } }, now);
  const foreign = db.save({ ...draft, project: task_id });
  const row = db.save({ ...draft, project: project_id });
  db.save(draft, undefined, task_id);
  assert.equal(render(db, {}, chat, now).badge, 2);
  act("rows_project_0", { item: String(foreign.id), checked: "true" });
  assert.equal(db.get(foreign.id).done, 0);
  render(db, {}, { ...chat, surface: "message", id: "frommessage",
    interaction: { id: "capture", values: { title: "Revisado", description: "Trecho" } } }, now);
  const linked = act("scope", { value: "linked" }).blocks.find((b) => b.type === "list")!;
  assert.equal(linked.items.length, 2);
  const saved = db.get(Number(linked.items.find((r) => r.label === "Revisado")!.id));
  assert.equal(saved.project, project_id);
  assert.equal(saved.task, task_id);
  const values = { item: String(row.id), action: "compose" };
  for (const delegate of [false, true]) {
    const block = act("rows_project_0", values, delegate).blocks[0];
    assert.ok(block.type === "compose" && block.delegate === delegate);
    assert.equal(db.get(row.id).task, "");
    act(block.id, {}, delegate);
    assert.equal(db.get(row.id).task, delegate ? task_id : "");
  }
});
