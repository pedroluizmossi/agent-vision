// Um daemon de mentira no nível do `fetch`, para os testes das outras máquinas conferirem o endereço e o corpo exatos de cada pedido.
import { vi } from "vitest";
import type { MachineInfo, MachinesOverview, RemoteTask, Task, TaskEvent } from "@/api";
import { taskCountsDefaults, taskDefaults } from "./fixtures";

export const MACHINE = "aaaaaaaa-0000-4000-8000-000000000001";
export const REMOTE = "bbbbbbbb-0000-4000-8000-000000000002";
export const PROJECT = "cccccccc-0000-4000-8000-000000000003";
const ts = "2026-12-30T10:00:00Z";

export const machine = (patch: Partial<MachineInfo> = {}): MachineInfo => ({
  id: MACHINE, generation: "g", name: "servidor", os: "linux x86_64", version: "0.50.0", created_at: ts, last_seen_at: ts, connected: true, connected_since: ts, ...patch,
});

export const overview = (patch: Partial<MachinesOverview> = {}): MachinesOverview => ({
  name: "mesa", listener: { configured: "0.0.0.0:7318", addr: "0.0.0.0:7318", fingerprint: "ff", error: null, warning: null }, machines: [machine()], central: null, ...patch,
});

export const copy = (patch: Partial<Task> = {}): Task => ({
  ...taskDefaults, id: REMOTE, agent: "codex", prompt: "corrija o login", cwd: "/srv/site", autonomy: "read_only", status: "running", created_at: ts, started_at: ts,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, ...patch,
});

export const remoteTask = (patch: Partial<RemoteTask> = {}): RemoteTask => ({
  id: REMOTE, machine_id: MACHINE, machine_name: "servidor", project_name: "site", delivery: "accepted", task: copy(),
  spec: { project_id: PROJECT, prompt: "corrija o login", autonomy: "read_only", isolated: false },
  permissions: ["talk", "review", "worktree", "publish"], pending: [], last_seq: 0, trimmed: false, created_at: ts, confirmed_at: ts, online: true, detached: false, withheld: false, ...patch,
});

export const said = (seq: number, text: string, type: "message" | "user_message" = "message") => ({ type, text, seq, ts, task_id: REMOTE }) as TaskEvent;

export interface Call { method: string; path: string; body: unknown }
type Answer = (call: Call) => unknown;

/** O status de uma recusa, no formato do daemon. */
export class Refusal {
  constructor(readonly status: number, readonly code: string, readonly error: string) {}
}

/** Um WebSocket que os testes acionam: `send` entrega uma mensagem do daemon e `open` repete a abertura (uma reconexão). */
export class FakeSocket {
  static last: FakeSocket;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
  static send(kind: string, data?: unknown) {
    FakeSocket.last.onmessage?.({ data: JSON.stringify({ kind, data }) });
  }
}

export function fakeDaemon(routes: Record<string, unknown | Answer>) {
  const calls: Call[] = [];
  const all: Record<string, unknown | Answer> = {
    "GET /tasks": [], "GET /tasks/counts": taskCountsDefaults, "GET /projects": [], "GET /agents": [], "GET /presets": [], "GET /bots": [],
    "GET /machines": overview(), "GET /remote-tasks": [], ...routes,
  };
  vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
    const path = String(input).replace(/^.*?\/api(?=\/)/, "");
    const call = { method: init?.method ?? "GET", path, body: init?.body ? JSON.parse(init.body as string) as unknown : undefined };
    calls.push(call);
    const route = all[`${call.method} ${path}`] ?? all[`${call.method} ${path.split("?")[0]}`];
    const answer = typeof route === "function" ? await (route as Answer)(call) : route;
    if (answer === undefined) return new Response(JSON.stringify({ error: "nada aqui", code: "not_found" }), { status: 404 });
    if (answer instanceof Refusal) return new Response(JSON.stringify(answer), { status: answer.status });
    return new Response(answer === null ? null : JSON.stringify(answer), { status: answer === null ? 204 : 200 });
  });
  vi.stubGlobal("WebSocket", FakeSocket);
  return {
    calls,
    routes: all,
    sent: (method: string, path: string) => calls.filter((call) => call.method === method && call.path.split("?")[0] === path),
  };
}
