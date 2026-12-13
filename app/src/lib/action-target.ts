import type { Project, Task } from "@/api";
import type { LocalSession } from "@/lib/sessions";

export type Open = { open: () => void };
type Copy = { copy: (text: string) => void };
export type Terminal = { terminal: () => void; opening: boolean };

export type ActionTarget =
  | ({ kind: "project"; project?: Project; editor: () => void; cwd: string; conversation: () => void; add: () => void; adding: boolean; remove: () => void } & Open & Copy & Terminal)
  | ({ kind: "session"; session: LocalSession; download: () => void; markdown: () => void; resume: () => void; projectId?: string } & Open & Copy & Terminal)
  | ({ kind: "task"; task: Task; pin: () => void; pinning: boolean; retry: () => void; cancel: () => void; pending: boolean; remove: () => void; rename: () => void; copyPrompt: () => void; review: () => void; exportTask: (action: "download" | "copy" | "copy-chat" | "link") => void } & Open)
  | ({ kind: "file"; path: string; scope: { kind: "task" | "project"; id: string }; edit?: () => void; diff?: () => void; ask?: () => void; reference?: () => void; close?: () => void } & Open & Copy)
  | ({ kind: "code"; text: string; cwd?: string } & Copy)
  | ({ kind: "message"; text: string; cwd: string; chat?: () => void; quote?: (text: string) => void } & Copy)
  | ({ kind: "work"; id: string } & Open & Copy)
  | { kind: "service"; id: string; prepare?: boolean }
  | { kind: "bot"; id: string }
  | { kind: "tab"; terminal: boolean; close: () => void; maximize: () => void; maximized: boolean };


export function isTarget<K extends "bot" | "service">(value: unknown, kind: K): value is Extract<ActionTarget, { kind: K }> {
  return !!value && typeof value === "object" && "kind" in value && value.kind === kind
    && "id" in value && typeof value.id === "string" && value.id.length > 0;
}
