import { expect, test } from "vitest";
import { agentNotes, agentToolCall } from "./agent-messages";

test("mensagem de teammate vira mensagem do agent, sem as tags nem o aviso em volta", () => {
  const text = "Another Claude session sent a message:\n<teammate-message teammate_id=\"gama\" color=\"blue\" summary=\"Confirma\">\ngama ativo. 6 vezes 9 = 54.\n</teammate-message>\n\nThis came from another Claude session.";
  expect(agentNotes(text)).toEqual([{ kind: "message", from: "gama", body: "gama ativo. 6 vezes 9 = 54.", report: false, encrypted: false }]);
});

test("aviso de ociosidade vira nota com o resumo", () => {
  const text = "<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"idleReason\":\"available\",\"result\":\"Avisei o team-lead.\"}\n</teammate-message>";
  expect(agentNotes(text)).toEqual([{ kind: "idle", from: "delta", summary: "Avisei o team-lead." }]);
});

test("mensagem entre sessões e do coordenador", () => {
  const cross = "<cross-session-message from=\"uds:/x.sock\" from-name=\"agent-vision-8c\" from-mode=\"prompting\">\nTerminei.\n</cross-session-message>";
  expect(agentNotes(cross)).toEqual([{ kind: "message", from: "agent-vision-8c", body: "Terminei.", report: false, encrypted: false }]);
  const coordinator = "The coordinator sent a message while you were working:\nRetome o lote 1.";
  expect(agentNotes(coordinator)).toEqual([{ kind: "message", from: "coordinator", body: "Retome o lote 1." }]);
});

test("texto do usuário não muda", () => {
  expect(agentNotes("revise o módulo de custo")).toBeNull();
  expect(agentNotes("<teammate-message teammate_id=\"x\"></teammate-message>")).toBeNull();
  // Um prompt que só cita o envelope continua do usuário, inteiro.
  expect(agentNotes("Leia linhas como <agent-message from=\"x\">oi</agent-message> no importador")).toBeNull();
  expect(agentNotes("Trate este caso:\n<irc from=\"parent\" agent=\"Main\">\noi\n</irc>")).toBeNull();
});

test("envelope do daemon: relatório do Codex, texto cifrado e IRC do Oh My Pi", () => {
  expect(agentNotes("<agent-message from=\"/root/eco\" kind=\"report\">\nPRONTO-1\n</agent-message>"))
    .toEqual([{ kind: "message", from: "eco", body: "PRONTO-1", report: true, encrypted: false }]);
  expect(agentNotes("<agent-message from=\"/root\" kind=\"message\" encrypted=\"true\">\n\n</agent-message>"))
    .toEqual([{ kind: "message", from: "root", body: "", report: false, encrypted: true }]);
  expect(agentNotes("[Wait interrupted by message]\n<irc from=\"parent\" agent=\"Main\">\nNotas do integrador.\n</irc>"))
    .toEqual([{ kind: "message", from: "Main", body: "Notas do integrador.", report: false, encrypted: false }]);
});

test("ferramentas de comunicação de cada CLI", () => {
  expect(agentToolCall("send_message", { target: "eco", message: "gAAAAABrBkNC9q0puJV0eOtQxVNiQ5lbM" }))
    .toEqual({ kind: "send", to: "eco", body: "", encrypted: true });
  expect(agentToolCall("vibe_send", { session: "sdl-estrutural", message: "Faça o commit." }))
    .toEqual({ kind: "send", to: "sdl-estrutural", body: "Faça o commit.", encrypted: false });
  expect(agentToolCall("write", { path: "agent://SemanticPipeline", content: "Pode fazer." }))
    .toEqual({ kind: "send", to: "SemanticPipeline", body: "Pode fazer.", encrypted: false });
  expect(agentToolCall("write", { path: "/tmp/a.txt", content: "x" })).toBeNull();
  expect(agentToolCall("spawn_agent", { task_name: "eco", message: "gAAAAABrBkM-_tSmYUGM44PhxsEr8WKF" }))
    .toMatchObject({ kind: "spawn", names: ["eco"], encrypted: true, prompt: null });
  expect(agentToolCall("vibe_spawn", { cli: "good", name: "tests-compilador", prompt: "Ligue os testes." }))
    .toMatchObject({ kind: "spawn", names: ["tests-compilador"], worker: true, agentType: "good" });
  expect(agentToolCall("task", { tasks: [{ agent: "fable", name: "LlmQueue", task: "Fila F4" }, { agent: "fable", name: "SemanticUi", task: "UI" }] }))
    .toMatchObject({ kind: "spawn", names: ["LlmQueue", "SemanticUi"] });
  expect(agentToolCall("bash", { command: "ls" })).toBeNull();
});

test("mensagens de envelopes diferentes saem na ordem do texto", () => {
  const text = "<irc from=\"parent\" agent=\"Main\">\nprimeira\n</irc>\n<agent-message from=\"/root/eco\" kind=\"message\">\nsegunda\n</agent-message>";
  expect(agentNotes(text)?.map((note) => note.kind === "message" && note.body)).toEqual(["primeira", "segunda"]);
});
