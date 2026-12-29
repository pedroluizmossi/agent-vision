import { expect, test } from "vitest";
import { isServiceProposal, proposalOf } from "./service-proposal";

test("reconhece a ferramenta no Claude Code e no Codex, e só ela", () => {
  expect(isServiceProposal("mcp__agent_vision__service_propose")).toBe(true);
  expect(isServiceProposal("agent_vision.service_propose")).toBe(true);
  expect(isServiceProposal("mcp__agent-vision__service_propose")).toBe(true);
  // Conversas do Codex gravadas até a 0.24, e o Oh My Pi, que chama tudo por `av_call`.
  expect(isServiceProposal("agent_vision/service_propose")).toBe(true);
  expect(isServiceProposal("av_call", { name: "service_propose", arguments: {} })).toBe(true);
  expect(isServiceProposal("av_call", { name: "service_start" })).toBe(false);
  expect(isServiceProposal("av_call")).toBe(false);
  expect(isServiceProposal("mcp__agent_vision__service_add")).toBe(true);
  expect(isServiceProposal("mcp__agent_vision__service_start")).toBe(false);
  expect(isServiceProposal("mcp__outro__service_propose")).toBe(false);
});

test("lê o rascunho do resultado do daemon e recusa o que não é o JSON dele", () => {
  const out = JSON.stringify({
    message: "Rascunho mostrado ao usuário",
    service: { name: "Front", command: "pnpm dev", cwd: "web", env: { PORT: "5173" } },
    existing: false,
    notes: "o front",
  });
  expect(proposalOf(out)).toEqual({
    service: { name: "Front", command: "pnpm dev", cwd: "web", env: { PORT: "5173" } },
    existing: false,
    created: false,
    project: null,
    envKept: [],
    notes: "o front",
  });
  expect(proposalOf(JSON.stringify({ service: { name: "x", command: "a", cwd: "" }, existing: true, env_kept: ["SENHA", 1] }))?.envKept).toEqual(["SENHA"]);
  const other = (project: unknown) => proposalOf(JSON.stringify({ service: { name: "x", command: "a", cwd: "" }, existing: false, project, notes: null }));
  expect(other({ id: "p2", name: "api" })?.project).toEqual({ id: "p2", name: "api" });
  expect(other({ name: "api" })).toBeNull();
  expect(proposalOf(JSON.stringify({ service: { name: "x", command: "a", cwd: "" }, existing: true, notes: null }))?.existing).toBe(true);
  for (const bad of [undefined, "", "erro: pasta fora do projeto", "[]", "{}", JSON.stringify({ service: { name: 1 } })]) {
    expect(proposalOf(bad)).toBeNull();
  }
});
