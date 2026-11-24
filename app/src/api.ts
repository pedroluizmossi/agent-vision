import i18next from "i18next";

// Espelha os tipos de crates/core/src/model.rs.

export type AgentKind = "claude_code" | "codex" | "omp";
export type Autonomy = "read_only" | "edit" | "full";
export type TaskStatus = "queued" | "running" | "completed" | "failed" | "cancelled";

export interface TaskSpec {
  agent: AgentKind;
  prompt: string;
  cwd: string;
  role?: string | null;
  model?: string | null;
  autonomy: Autonomy;
  /** Roda numa worktree e branch próprias, sem tocar na pasta do projeto. */
  isolated?: boolean;
}

export type WorktreeState = "active" | "merged" | "discarded";

export interface TaskWorktree {
  repo: string;
  name: string;
  path: string;
  /** Pasta onde o agent roda, dentro da worktree. */
  dir: string;
  branch: string;
  base: string;
  commit: string | null;
  state: WorktreeState;
}

export type FileChange = "added" | "modified" | "deleted" | "renamed";

export interface FileDiff {
  path: string;
  old_path: string | null;
  change: FileChange;
  additions: number;
  deletions: number;
  binary: boolean;
  truncated: boolean;
  patch: string;
}

export interface TaskReview {
  files: FileDiff[];
  omitted: number;
  additions: number;
  deletions: number;
  /** Branch do projeto que recebe o merge; `null` com HEAD destacado. */
  target_branch: string | null;
}

export interface Task extends TaskSpec {
  id: string;
  status: TaskStatus;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  exit_code: number | null;
  session_id: string | null;
  cost_usd: number | null;
  summary: string | null;
  retry_of: string | null;
  turns: number;
  worktree?: TaskWorktree | null;
}

export type EventKind =
  | { type: "status"; status: TaskStatus }
  | { type: "user_message"; text: string }
  | { type: "session_started"; session_id: string; model: string | null }
  | { type: "message"; text: string }
  | { type: "thinking"; text: string }
  | { type: "tool_call"; id: string | null; name: string; input: unknown }
  | { type: "tool_result"; id: string | null; output: string; is_error: boolean }
  | {
      type: "result";
      text: string | null;
      is_error: boolean;
      cost_usd: number | null;
      duration_ms: number | null;
    }
  | { type: "stderr"; line: string }
  | { type: "raw"; line: string }
  | { type: "error"; message: string };

export type TaskEvent = EventKind & { task_id: string; seq: number; ts: string };

export type BusMessage =
  | { kind: "task_updated"; data: Task }
  | { kind: "task_event"; data: TaskEvent }
  | { kind: "task_deleted"; data: string }
  | { kind: "projects_changed" }
  | { kind: "resync" };

export interface Project {
  id: string;
  name: string;
  path: string;
  created_at: string;
}

export type TaskCounts = Record<TaskStatus, number>;

export interface ModelInfo {
  /** Valor passado para `--model`. */
  id: string;
  name: string;
  description: string | null;
  provider: string | null;
  default: boolean;
}

export interface GitCommit {
  id: string;
  short_id: string;
  summary: string;
  author: string;
  time: string;
}

export interface GitInfo {
  root: string;
  branch: string | null;
  head: GitCommit | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  staged: number;
  unstaged: number;
  untracked: number;
  conflicted: number;
}

export interface AgentInfo {
  kind: AgentKind;
  label: string;
  binary: string;
  path: string | null;
  available: boolean;
}

export interface TerminalTarget {
  agent: AgentKind;
  cwd: string;
  session_id: string | null;
}

export interface TerminalInfo extends TerminalTarget {
  id: string;
  exit_code: number | null;
}

export const DAEMON_ADDR: string = import.meta.env.VITE_AV_ADDR ?? "127.0.0.1:7317";
const BASE = `http://${DAEMON_ADDR}/api`;

export class ApiError extends Error {
  constructor(message: string, readonly status: number) {
    super(message);
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(`${BASE}${path}`, {
    ...init,
    headers: init?.body ? { "Content-Type": "application/json" } : undefined,
  });
  if (!resp.ok) {
    const body = await resp.json().catch(() => ({}));
    throw new ApiError(body.error ?? i18next.t("error.daemonResponse", { status: resp.status }), resp.status);
  }
  const text = await resp.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

export const api = {
  health: () => request<{ ok: boolean; version: string }>("/health"),
  agents: () => request<AgentInfo[]>("/agents"),
  models: (kind: AgentKind, signal?: AbortSignal) =>
    request<ModelInfo[]>(`/agents/${kind}/models`, { signal }),
  tasks: (limit = 200, before?: string) =>
    request<Task[]>(`/tasks?limit=${limit}${before ? `&before=${before}` : ""}`),
  task: (id: string) => request<Task>(`/tasks/${id}`),
  taskCounts: () => request<TaskCounts>("/tasks/counts"),
  deleteTask: (id: string) => request<void>(`/tasks/${id}`, { method: "DELETE" }),
  projects: () => request<Project[]>("/projects"),
  addProject: (path: string) =>
    request<Project>("/projects", { method: "POST", body: JSON.stringify({ path }) }),
  removeProject: (id: string) => request<void>(`/projects/${id}`, { method: "DELETE" }),
  projectGit: (id: string) => request<GitInfo | null>(`/projects/${id}/git`),
  events: (id: string, after?: number) =>
    request<TaskEvent[]>(`/tasks/${id}/events${after != null ? `?after=${after}` : ""}`),
  submit: (spec: TaskSpec) =>
    request<Task>("/tasks", { method: "POST", body: JSON.stringify(spec) }),
  cancel: (id: string) => request<void>(`/tasks/${id}/cancel`, { method: "POST" }),
  retry: (id: string) => request<Task>(`/tasks/${id}/retry`, { method: "POST" }),
  sendMessage: (id: string, text: string) =>
    request<Task>(`/tasks/${id}/messages`, { method: "POST", body: JSON.stringify({ text }) }),
  wsUrl: () => `ws://${DAEMON_ADDR}/api/ws`,
  taskReview: (id: string) => request<TaskReview>(`/tasks/${id}/review`),
  mergeWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/merge`, { method: "POST" }),
  discardWorktree: (id: string) => request<Task>(`/tasks/${id}/worktree/discard`, { method: "POST" }),
  terminals: () => request<TerminalInfo[]>("/terminals"),
  openTerminal: (target: TerminalTarget & { cols: number; rows: number }) =>
    request<TerminalInfo>("/terminals", { method: "POST", body: JSON.stringify(target) }),
  closeTerminal: (id: string) => request<void>(`/terminals/${id}/close`, { method: "POST" }),
  terminalWsUrl: (id: string) => `ws://${DAEMON_ADDR}/api/terminals/${id}/ws`,
};

export const AGENT_LABEL: Record<AgentKind, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  omp: "Oh My Pi",
};

export function isAgentKind(value: unknown): value is AgentKind {
  return typeof value === "string" && Object.hasOwn(AGENT_LABEL, value);
}

export const isTerminal = (s: TaskStatus) =>
  s === "completed" || s === "failed" || s === "cancelled";
