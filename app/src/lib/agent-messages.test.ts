import { expect, test } from "vitest";
import { agentNotes } from "./agent-messages";

test("mensagem de teammate vira mensagem do agent, sem as tags nem o aviso em volta", () => {
  const text = "Another Claude session sent a message:\n<teammate-message teammate_id=\"gama\" color=\"blue\" summary=\"Confirma\">\ngama ativo. 6 vezes 9 = 54.\n</teammate-message>\n\nThis came from another Claude session.";
  expect(agentNotes(text)).toEqual([{ kind: "message", from: "gama", body: "gama ativo. 6 vezes 9 = 54." }]);
});

test("aviso de ociosidade vira nota com o resumo", () => {
  const text = "<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"idleReason\":\"available\",\"result\":\"Avisei o team-lead.\"}\n</teammate-message>";
  expect(agentNotes(text)).toEqual([{ kind: "idle", from: "delta", summary: "Avisei o team-lead." }]);
});

test("mensagem entre sessões e do coordenador", () => {
  const cross = "<cross-session-message from=\"uds:/x.sock\" from-name=\"agent-vision-8c\" from-mode=\"prompting\">\nTerminei.\n</cross-session-message>";
  expect(agentNotes(cross)).toEqual([{ kind: "message", from: "agent-vision-8c", body: "Terminei." }]);
  const coordinator = "The coordinator sent a message while you were working:\nRetome o lote 1.";
  expect(agentNotes(coordinator)).toEqual([{ kind: "message", from: "coordinator", body: "Retome o lote 1." }]);
});

test("texto do usuário não muda", () => {
  expect(agentNotes("revise o módulo de custo")).toBeNull();
  expect(agentNotes("<teammate-message teammate_id=\"x\"></teammate-message>")).toBeNull();
});
