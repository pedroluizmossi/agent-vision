import { expect, test } from "vitest";
import type { Task, WorkflowRunItem } from "@/api";
import { attentionTaskKey, attentionTaskStamp } from "./home-tasks";
import {
  attentionRunKey,
  attentionRunStamp,
  conversationWorks,
  FAILURE_WINDOW_MS,
} from "./conversation-works";
import { taskDefaults } from "@/test/fixtures";

const now = Date.parse("2026-12-01T12:00:00Z");
const at = (hoursAgo: number) => new Date(now - hoursAgo * 3_600_000).toISOString();

const base: Task = { ...taskDefaults,
  id: "conversa",
  agent: "claude_code",
  prompt: "peça ao Revisor",
  cwd: "/p",
  autonomy: "full",
  status: "running",
  created_at: at(5),
  started_at: at(5),
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
  meta: { "assistant.role": "conversation" },
};

const task = (id: string, extra: Partial<Task> = {}): Task => ({
  ...base,
  parent_id: "conversa",
  root_id: "conversa",
  ...extra,
  id,
});

const run = (id: string, extra: Partial<WorkflowRunItem> = {}): WorkflowRunItem => ({
  id,
  workflow: "corrigir",
  title: "Corrigir bug",
  hash: "h",
  project: "p1",
  inputs: {},
  status: "running",
  started_at: at(1),
  finished_at: null,
  error: null,
  waited_secs: 0,
  waiting_since: null,
  resumed_from: null,
  origin: "user",
  origin_id: "conversa",
  progress: { total: 4, done: 1, failed: 0, running: [] },
  ...extra,
});

test("junta tarefa delegada e workflow da conversa, e ignora execução de outra origem", () => {
  const tree = [base, task("t1", { title: "Conferir o README", created_at: at(0.5) })];
  const works = conversationWorks({
    task: base,
    tree,
    runs: [run("r1"), run("r2", { origin_id: "outra" })],
    now,
  });
  expect(works.map((w) => [w.kind, w.id])).toEqual([["run", "r1"], ["task", "t1"]]);
});

test("conversa que não é do Assistente não inclui execuções", () => {
  const chat = { ...base, meta: {} };
  const works = conversationWorks({
    task: chat,
    tree: [chat, task("t1", { title: "um" })],
    runs: [run("r1", { origin_id: chat.id })],
    now,
  });
  expect(works.map((w) => w.kind)).toEqual(["task"]);
});

test("ordena espera você, falhou e em andamento, o mais novo primeiro, sem concluído nem cancelado", () => {
  const tree = [
    base,
    task("fila", { status: "queued", created_at: at(2), started_at: null }),
    task("rodando", { status: "running", started_at: at(0.2), created_at: at(0.3) }),
    task("permissao", { status: "running", waiting: "permission", started_at: at(3) }),
    task("travada", { status: "blocked", started_at: at(4) }),
    task("falhou-antiga", { status: "failed", started_at: at(6), finished_at: at(5) }),
    task("falhou-nova", { status: "failed", started_at: at(1.5), finished_at: at(1) }),
    task("concluida", { status: "completed", finished_at: at(0.1) }),
    task("revisao", { status: "review", finished_at: at(0.1) }),
    task("cancelada", { status: "cancelled", finished_at: at(0.1) }),
  ];
  const runs = [
    run("r-falhou-old", { status: "failed", started_at: at(4), finished_at: at(3) }),
    run("r-falhou-new", { status: "failed", started_at: at(2), finished_at: at(1.5) }),
    run("r-espera", { status: "running", waiting_since: at(0.5), started_at: at(2.5) }),
    run("r-rodando", { status: "running", started_at: at(0.1) }),
    run("r-ok", { status: "succeeded", finished_at: at(0.1) }),
    run("r-cancelado", { status: "cancelled", finished_at: at(0.1) }),
  ];
  const works = conversationWorks({ task: base, tree, runs, now });
  expect(works.map((w) => [w.id, w.group])).toEqual([
    ["r-espera", "waiting"],
    ["permissao", "waiting"],
    ["travada", "waiting"],
    ["falhou-nova", "failed"],
    ["r-falhou-new", "failed"],
    ["r-falhou-old", "failed"],
    ["falhou-antiga", "failed"],
    ["r-rodando", "running"],
    ["rodando", "running"],
    ["fila", "running"],
  ]);
});

test("execução com waiting_since e status running conta como espera você", () => {
  const works = conversationWorks({ task: base, tree: [base], runs: [run("r1", { waiting_since: at(0.2) })], now });
  expect(works[0]?.group).toBe("waiting");
});

test("plano coordenado exclui as leads, o que está abaixo delas e as tarefas de passo de workflow", () => {
  const tree = [
    base,
    task("lead", { title: "Execução do plano" }),
    task("abaixo-da-lead", { parent_id: "lead", title: "etapa" }),
    task("neto", { parent_id: "abaixo-da-lead", title: "neto" }),
    task("passo", { meta: { "workflow-run.id": "r1", "workflow-run.name": "corrigir" }, title: "passo" }),
    task("solto", { title: "solto" }),
  ];
  const works = conversationWorks({ task: base, tree, runs: [], leads: ["lead"], now });
  expect(works.map((w) => w.id)).toEqual(["solto"]);
});

test("na orquestração direta, nenhuma tarefa abaixo da própria conversa entra", () => {
  const tree = [base, task("a", { title: "a" }), task("b", { parent_id: "a", title: "b" })];
  const works = conversationWorks({ task: base, tree, runs: [], leads: [base.id], now });
  expect(works).toEqual([]);
});

test("descendente mais funda entra só quando espera permissão", () => {
  const tree = [
    base,
    task("meio", { title: "meio" }),
    task("fundo-permissao", { parent_id: "meio", status: "running", waiting: "permission" }),
    task("fundo-rodando", { parent_id: "meio", status: "running" }),
  ];
  const works = conversationWorks({ task: base, tree, runs: [], now });
  expect(works.map((w) => w.id)).toEqual(["fundo-permissao", "meio"]);
});

test("falha some após 24 horas, quando dispensada com o mesmo carimbo, quando repetida ou quando a execução foi retomada", () => {
  const failed = task("falhou", { status: "failed", started_at: at(2), finished_at: at(1) });
  const old = task("velha", { status: "failed", finished_at: new Date(now - FAILURE_WINDOW_MS - 1_000).toISOString() });
  const retried = task("repetida", { status: "failed", finished_at: at(1) });
  const retry = task("tentativa", { status: "running", retry_of: "repetida" });
  const r = run("r1", { status: "failed", started_at: at(2), finished_at: at(1) });
  const resumed = run("r2", { status: "running", resumed_from: "r1" });
  const oldRun = run("r3", { status: "failed", started_at: at(30), finished_at: new Date(now - FAILURE_WINDOW_MS - 1_000).toISOString() });
  const dismissed = {
    [attentionTaskKey("falhou")]: attentionTaskStamp(failed),
    [attentionRunKey("r1")]: attentionRunStamp(r),
    outro: "fica",
  };
  const works = conversationWorks({
    task: base,
    tree: [base, failed, old, retried, retry],
    runs: [r, resumed, oldRun],
    dismissed,
    now,
  });
  expect(works.map((w) => w.id)).toEqual(["r2", "tentativa"]);
});

test("falha dispensada reaparece quando o carimbo muda", () => {
  const failed = task("falhou", { status: "failed", finished_at: at(1) });
  const stamp = attentionTaskStamp(failed);
  const dismissed = { [attentionTaskKey("falhou")]: stamp };
  expect(conversationWorks({ task: base, tree: [base, failed], now, dismissed })).toEqual([]);
  const again = { ...failed, finished_at: at(0.1) };
  expect(conversationWorks({ task: base, tree: [base, again], now, dismissed }).map((w) => w.id)).toEqual(["falhou"]);
  const r = run("r1", { status: "failed", finished_at: at(1) });
  const runDismissed = { [attentionRunKey("r1")]: attentionRunStamp(r) };
  expect(conversationWorks({ task: base, tree: [base], runs: [r], now, dismissed: runDismissed })).toEqual([]);
  const failedAgain = { ...r, finished_at: at(0.1) };
  expect(conversationWorks({ task: base, tree: [base], runs: [failedAgain], now, dismissed: runDismissed }).map((w) => w.id)).toEqual(["r1"]);
});
