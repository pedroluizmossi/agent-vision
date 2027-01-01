// As regras que valem para todo aviso, conferidas pelo efeito: o que aparece no app, o que vai ao sistema e o bipe.
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { api, type AssistantAction, type Job, type RemoteTask, type Task, type WorkItemChange } from "@/api";
import { keys } from "@/lib/daemon/cache";
import { setDnd } from "@/lib/dnd";
import * as notify from "@/lib/notify";
import { closeSystemNotice, systemNotices } from "@/lib/system-notice";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";
import { taskDefaults } from "@/test/fixtures";
import { MACHINE, remoteTask } from "@/test/remote";

const ts = "2026-12-01T10:00:00Z";
const running = {
  ...taskDefaults, id: "aaaaaaaa-1111", agent: "codex", title: "Faxina", prompt: "limpe", cwd: "/p", status: "running", created_at: ts, turns: 1,
  finished_at: null, summary: null, asking: false, cost_usd: 0.5, meta: {},
} as unknown as Task;
const ended = (status: Task["status"]): Task => ({ ...running, status, finished_at: ts, summary: "Pronto." });
const question = { number: 1, text: "Sigo?", options: [], state: "open", created_at: ts };
const action = { id: "a1", task_id: running.id, tool: "worktree_merge", summary: "Mesclar", arguments: {}, state: "pending", created_at: ts } as unknown as AssistantAction;
const change = { provider: "github", id: "7", title: "Erro", url: "", kind: "state", at: ts, projects: [], seen: false } as unknown as WorkItemChange;

const remote = (patch: Partial<RemoteTask> = {}) => remoteTask({ id: running.id, task: running, ...patch });
const remoteAt = `#/machines/${MACHINE}/tasks/${running.id}`;

let qc: QueryClient;
let system: string[] = [];
let beeps = 0;
const spies = () => [toast.success, toast.info, toast.error].reduce((sum, fn) => sum + vi.mocked(fn).mock.calls.length, 0);

const settings = (patch: Partial<UserSettings> = {}) =>
  localStorage.setItem("av.settings", JSON.stringify({ ...DEFAULT_SETTINGS, language: "pt-BR", notifyCancelled: true, notifyWorkItems: true, costAlertUsd: 1, ...patch }));

const transition = (before: Task, after: Task) => {
  qc.setQueryData(keys.task(after.id), after);
  const notices = notify.taskNotices(qc);
  notices.changed(before, after);
  notices.stop();
};

interface Case {
  /** A função que o manda: todo `notify*` do módulo precisa estar aqui. */
  by: string;
  send: () => void;
  /** A opção que o desliga sozinha. */
  off?: Partial<UserSettings>;
  /** O endereço em que ele já está à vista. */
  seenAt?: string;
}
const at = `#/tasks/${running.id}`;
const CASES: Record<string, Case> = {
  "tarefa concluída": { by: "notifyTaskFinished", send: () => notify.notifyTaskFinished(qc, ended("completed")), off: { notifyCompleted: false }, seenAt: at },
  "tarefa para revisar": { by: "notifyTaskFinished", send: () => notify.notifyTaskFinished(qc, ended("review")), off: { notifyReview: false }, seenAt: at },
  "tarefa que falhou": { by: "notifyTaskFinished", send: () => notify.notifyTaskFinished(qc, ended("failed")), off: { notifyFailed: false }, seenAt: at },
  "tarefa cancelada": { by: "notifyTaskFinished", send: () => notify.notifyTaskFinished(qc, ended("cancelled")), off: { notifyCancelled: false }, seenAt: at },
  pergunta: { by: "taskNotices", send: () => transition(running, { ...running, questions: [question] } as Task), off: { notifyApproval: false }, seenAt: at },
  "parada no meio do turno": { by: "taskNotices", send: () => transition(running, { ...running, waiting: "permission" } as Task), off: { notifyApproval: false }, seenAt: at },
  "pedido de aprovação": { by: "notifyRequest", send: () => void notify.notifyRequest(qc, running, action), off: { notifyApproval: false }, seenAt: at },
  // O custo avisa também quem olha a conversa: ali nada mais o conta.
  custo: { by: "notifyCostAlert", send: () => notify.notifyCostAlert(qc, { ...running, cost_usd: 2 }, running), off: { costAlertUsd: null } },
  "fim em outra máquina": { by: "notifyRemote", send: () => notify.notifyRemote(remote(), remote({ task: ended("completed") }), new Set()), off: { notifyCompleted: false }, seenAt: remoteAt },
  "pergunta em outra máquina": { by: "notifyRemote", send: () => notify.notifyRemote(remote(), remote({ task: { ...running, questions: [question] } as Task }), new Set()), off: { notifyApproval: false }, seenAt: remoteAt },
  "recusa de outra máquina": { by: "notifyRemote", send: () => notify.notifyRemote(remote({ delivery: "sent", task: undefined }), remote({ delivery: "rejected", task: undefined }), new Set()), off: { notifyFailed: false }, seenAt: remoteAt },
  "workflow parado": { by: "notifyWorkflow", send: () => notify.notifyWorkflow("run-1", { workflow: "w", status: "waiting_human", detail: "?" }), off: { notifyApproval: false }, seenAt: "#/workflows?run=run-1" },
  "workflow que acabou": { by: "notifyWorkflow", send: () => notify.notifyWorkflow("run-1", { workflow: "w", status: "succeeded", detail: "" }), off: { notifyCompleted: false }, seenAt: "#/workflows?run=run-1" },
  "resumo do dia": { by: "notifySummary", send: () => notify.notifySummary("Hoje", "1 tarefa") },
  job: { by: "notifyJobFinished", send: () => notify.notifyJobFinished({ id: "j", kind: "k", status: "done", started_at: ts } as Job, "Benchmarks"), off: { notifyJobs: false } },
  "work item": { by: "notifyWorkItemChanges", send: () => notify.notifyWorkItemChanges([change], () => "mudou"), off: { notifyWorkItems: false } },
};
const cases = Object.entries(CASES);

beforeEach(() => {
  qc = new QueryClient();
  system = [];
  beeps = 0;
  settings();
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  for (const kind of ["success", "info", "error"] as const) vi.spyOn(toast, kind).mockReturnValue("t");
  vi.stubGlobal("Notification", class {
    static permission = "granted";
    close() {}
    constructor(title: string) { system.push(title); }
  });
  const node = { connect: (target: unknown) => target };
  vi.stubGlobal("AudioContext", class {
    currentTime = 0;
    destination = {};
    createOscillator() { return { ...node, frequency: {}, start: () => { beeps++; }, stop() {} }; }
    createGain() { return { ...node, gain: { setValueAtTime() {}, exponentialRampToValueAtTime() {} } }; }
    close() { return Promise.resolve(); }
  });
});

afterEach(() => {
  for (const { id } of systemNotices()) void closeSystemNotice(id);
  setDnd(null);
  window.location.hash = "";
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** O que saiu: avisos no app, avisos do sistema e bipes. */
async function out(send: () => void, focused: boolean) {
  vi.spyOn(document, "hasFocus").mockReturnValue(focused);
  const before = [spies(), system.length, beeps] as const;
  send();
  await new Promise((resolve) => setTimeout(resolve, 5));
  return { app: spies() - before[0], system: system.length - before[1], beeps: beeps - before[2] };
}
const nothing = { app: 0, system: 0, beeps: 0 };

test("só a entrega mostra um aviso do sistema", () => {
  const sources = import.meta.glob<string>("/src/**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true });
  const users = Object.entries(sources).filter(([path, text]) => !path.includes(".test.") && /\b(showSystemNotice|new Notification)\(/.test(text));
  expect(users.map(([path]) => path).sort()).toEqual(["/src/lib/notice-delivery.ts", "/src/lib/system-notice.ts"]);
});

test("todo aviso do módulo está nesta lista", () => {
  const senders = Object.keys(notify).filter((name) => /^notify/.test(name) && name !== "notifyTest");
  expect(senders.filter((name) => !cases.some(([, one]) => one.by === name))).toEqual([]);
});

describe.each(cases)("%s", (_name, { send, off, seenAt }) => {
  test("segue o canal e o foco, com um bipe só quando pedido", async () => {
    expect(await out(send, true)).toEqual({ app: 1, system: 0, beeps: 0 });
    expect(await out(send, false)).toEqual({ app: 0, system: 1, beeps: 0 });
    settings({ notifyChannel: "app", notifySound: true });
    expect(await out(send, false)).toEqual({ app: 1, system: 0, beeps: 1 });
    settings({ notifyChannel: "system", notifySound: true });
    expect(await out(send, true)).toEqual({ app: 0, system: 1, beeps: 1 });
  });

  test("cala no Não perturbe e com as notificações desligadas", async () => {
    setDnd(Date.now() + 60_000);
    expect(await out(send, true)).toEqual(nothing);
    expect(await out(send, false)).toEqual(nothing);
    setDnd(null);
    settings({ notifications: false });
    expect(await out(send, true)).toEqual(nothing);
    expect(await out(send, false)).toEqual(nothing);
  });

  test("a opção dele o desliga, e o que já está à vista não avisa", async () => {
    if (off) {
      settings(off);
      expect(await out(send, false)).toEqual(nothing);
      settings();
    }
    window.location.hash = seenAt ?? at;
    expect(await out(send, true)).toEqual({ ...nothing, app: seenAt ? 0 : 1 });
    expect(await out(send, false)).toEqual({ ...nothing, system: 1 });
  });
});

test("Testar notificação ignora o Não perturbe, as opções e o foco, e mostra nos dois lugares", async () => {
  setDnd(Date.now() + 60_000);
  const draft = { ...DEFAULT_SETTINGS, notifications: false, notifyCompleted: false, notifySound: true };
  for (const focused of [true, false]) expect(await out(() => notify.notifyTest(draft), focused)).toEqual({ app: 1, system: 1, beeps: 1 });
  expect(await out(() => notify.notifyTest({ ...draft, notifyChannel: "app" }), false)).toEqual({ app: 1, system: 0, beeps: 1 });
  expect(await out(() => notify.notifyTest({ ...draft, notifyChannel: "system" }), true)).toEqual({ app: 0, system: 1, beeps: 1 });
});
