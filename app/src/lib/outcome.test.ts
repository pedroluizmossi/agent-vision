import { expect, test } from "vitest";
import { outcomeOf, outcomeText } from "./outcome";

const ID = "b171fe52-368d-4aa3-96c6-956368b4e1bc";
const done = (result: string) => `[agent-vision] O usuário aprovou: Fazer X.\n\nResultado:\n${result}`;
const empty = { task: null, project: null, agent: null, status: null, fields: [], text: "", edited: [] };

test("o resultado com tarefa traz o id e os campos úteis, sem o resto", () => {
  expect(outcomeOf(done(JSON.stringify({ id: ID, work_id: null, status: "queued", project: "loja", agent: "Claude Code", autonomy: "full", returns: "x" }))))
    .toEqual({ ...empty, task: ID, status: "queued", project: "loja", agent: "Claude Code" });
  // O nome do campo muda de uma ferramenta para outra.
  expect(outcomeOf(done(JSON.stringify({ task: ID, status: "running" }))).task).toBe(ID);
  expect(outcomeOf(done(JSON.stringify({ task_id: ID, project: { id: ID, name: "loja" } })))).toMatchObject({ task: ID, project: "loja" });
});

test("sem tarefa, os campos que o app não conhece continuam legíveis", () => {
  expect(outcomeOf(done(JSON.stringify({ id: ID, name: "Loja", path: "/dev/loja", novo: ["a", "b"], total: 2, dentro: { x: 1 }, ok: true }))))
    .toEqual({ ...empty, fields: [["name", "Loja"], ["path", "/dev/loja"], ["novo", "a, b"], ["total", "2"]] });
  expect(outcomeOf(done(JSON.stringify({ id: ID, deleted: true })))).toEqual(empty);
  expect(outcomeOf(done('{"id":"abc"}')).task).toBeNull();
});

test("o que não é JSON fica como texto, e a falha diz a causa", () => {
  for (const text of ["pronto", "{\"id\":\"cortado…", "[1]", "null"]) expect(outcomeOf(done(text))).toEqual({ ...empty, text });
  expect(outcomeOf(done(""))).toEqual(empty);
  expect(outcomeOf("[agent-vision] O usuário aprovou, mas a execução falhou: Fazer X.\n\nErro: a tarefa está rodando\n\ntente depois").text)
    .toBe("a tarefa está rodando\n\ntente depois");
  expect(outcomeOf("[agent-vision] O usuário recusou: Fazer X. Não tente de novo sem ele pedir.")).toEqual(empty);
  expect(outcomeOf("[agent-vision] O pedido deixou de valer: Fazer X.\n\nMotivo: já foi mesclado").text).toBe("já foi mesclado");
});

test("os itens editados da proposta viram os nomes deles", () => {
  const note = "\n\nAntes de responder, o usuário editou estes itens da proposta. Vale o texto dele, também se for preciso propor de novo:\n";
  const message = done(JSON.stringify({ project: "loja" })) + note;
  expect(outcomeOf(message + JSON.stringify([{ title: "API" }, { title: "Tela" }]))).toEqual({ ...empty, project: "loja", edited: ["API", "Tela"] });
  expect(outcomeText(message + JSON.stringify([{ title: "API" }]))).toBe("loja\nAPI");
  // Cortada, a lista não se perde.
  expect(outcomeOf(message + '[{"title":"AP…').text).toContain('"AP…');
});
