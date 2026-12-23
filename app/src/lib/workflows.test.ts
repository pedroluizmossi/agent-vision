import { expect, test } from "vitest";
import type { WorkflowRunItem, WorkflowStepRun } from "@/api";
import { canResumeRun, freeTitle, groupSteps, initialInputs, missingInputs, runRatio, sortRuns, workflowName } from "./workflows";

test("o nome do arquivo sai do título", () => {
  expect(workflowName("Revisão do PR #12!")).toBe("revisao-do-pr-12");
  expect(workflowName("  ")).toBe("");
  const long = workflowName(`${"palavra ".repeat(12)}`);
  expect(long.length).toBeLessThanOrEqual(64);
  expect(long.endsWith("palavra")).toBe(true);
  expect(freeTitle("Revisar", ["revisar", "revisar-2"])).toBe("Revisar 3");
});

test("freeTitle não entra em loop infinito quando o título já está no limite de 64 caracteres", () => {
  const full = "a".repeat(64);
  const next = freeTitle(full, [full]);
  expect(workflowName(next)).toBe(`${"a".repeat(62)}-2`);
  expect(workflowName(next).length).toBeLessThanOrEqual(64);
  const third = freeTitle(full, [full, workflowName(next)]);
  expect(workflowName(third)).toBe(`${"a".repeat(62)}-3`);
});

test("retomar só o que não terminou bem", () => {
  expect(canResumeRun({ status: "failed", error: "x" })).toBe(true);
  expect(canResumeRun({ status: "succeeded", error: "aviso: um passo falhou" })).toBe(true);
  expect(canResumeRun({ status: "succeeded", error: null })).toBe(false);
  expect(canResumeRun({ status: "waiting_human", error: null })).toBe(false);
});

test("a lista começa por quem espera a pessoa", () => {
  const run = (id: string, status: WorkflowRunItem["status"], started_at: string) => ({ id, status, started_at }) as WorkflowRunItem;
  const runs = [
    run("velha", "succeeded", "2026-12-01T10:00:00Z"), run("nova", "failed", "2026-12-02T10:00:00Z"),
    run("roda", "running", "2026-11-01T10:00:00Z"), run("espera", "waiting_human", "2026-10-01T10:00:00Z"),
  ];
  expect(sortRuns(runs).map((r) => r.id)).toEqual(["espera", "roda", "nova", "velha"]);
  expect(runRatio({ total: 4, done: 1, failed: 1, running: [] })).toBe(0.5);
  expect(runRatio({ total: 0, done: 0, failed: 0, running: [] })).toBe(0);
});

test("os itens do laço ficam dentro do passo, na ordem da lista", () => {
  const step = (key: string) => ({ step: key }) as WorkflowStepRun;
  const groups = groupSteps(["a", "b", "b[10]", "b[2]", "c"].map(step));
  expect(groups.map((g) => [g.step.step, g.items.map((i) => i.step)])).toEqual([["a", []], ["b", ["b[2]", "b[10]"]], ["c", []]]);
});

test("o formulário começa com os padrões e aponta a obrigatória vazia", () => {
  const inputs = [
    { id: "pedido", type: "text" as const, required: true, choices: [] },
    { id: "rapido", type: "bool" as const, required: false, choices: [] },
    { id: "nivel", type: "choice" as const, required: true, default: "a", choices: ["a", "b"] },
  ];
  const values = initialInputs(inputs);
  expect(values).toEqual({ pedido: "", rapido: "false", nivel: "a" });
  expect(missingInputs(inputs, values).map((i) => i.id)).toEqual(["pedido"]);
});
