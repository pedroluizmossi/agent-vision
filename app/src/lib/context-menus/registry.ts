import { CopyIcon, FolderPlusIcon, FolderXIcon, LayoutDashboardIcon, MessagesSquareIcon, PinIcon, PinOffIcon, SquareTerminalIcon, type LucideIcon } from "lucide-react";
import type { Project, Task } from "@/api";
import { bulkApplies } from "@/lib/bulk";
import { defineActions, isActionEnabled, runAction } from "@/lib/actions";
import { runCommand } from "@/lib/commands";
import type { LocalSession } from "@/lib/sessions";
import type { DelegatePrefill } from "@/lib/ask-agent";

type Open = { open: () => void };
type Copy = { copy: (text: string) => void };
type Terminal = { terminal: () => void; opening: boolean };

export type MenuTarget =
  | ({ kind: "project"; project?: Project; editor: () => void; cwd: string; conversation: () => void; add: () => void; adding: boolean; remove: () => void } & Open & Copy & Terminal)
  | ({ kind: "session"; session: LocalSession; download: () => void; markdown: () => void; resume: () => void; projectId?: string } & Open & Copy & Terminal)
  | ({ kind: "task"; task: Task; pin: () => void; pinning: boolean; retry: () => void; cancel: () => void; pending: boolean; remove: () => void; rename: () => void; copyPrompt: () => void; review: () => void; exportTask: (action: "download" | "copy" | "copy-chat" | "link") => void } & Open)
  | ({ kind: "file"; path: string; scope: { kind: "task" | "project"; id: string }; edit?: () => void; diff?: () => void; ask?: () => void; reference?: () => void; close?: () => void } & Open & Copy)
  | ({ kind: "code"; text: string; cwd?: string } & Copy)
  | ({ kind: "message"; text: string; cwd: string; chat?: () => void; quote?: (text: string) => void } & Copy)
  | ({ kind: "work"; id: string } & Open & Copy)
  | { kind: "bot"; id: string }
  | { kind: "tab"; terminal: boolean; close: () => void; maximize: () => void; maximized: boolean };

type Kind = MenuTarget["kind"];
type Target<K extends Kind> = Extract<MenuTarget, { kind: K }>;
interface Entry<T> {
  id: string;
  title: string;
  icon?: LucideIcon;
  group: number;
  order: number;
  destructive?: boolean;
  confirm?: (target: T) => string | undefined;
  when?: (target: T) => boolean;
  enabled?: (target: T) => boolean;
  run: (target: T) => void;
}

const entries: { kind: Kind; id: string; group: number; order: number; destructive?: boolean; confirm: (target: MenuTarget) => string | undefined; visible: (target: MenuTarget) => boolean }[] = [];

// A lista de ações é estática. O alvo (inclusive os callbacks) pertence à linha que abriu o menu.
function register<K extends Kind>(kind: K, items: Entry<Target<K>>[]) {
  defineActions(items.map((item) => {
    const id = `context.${kind}.${item.id}`;
    const matches = (target: unknown): target is Target<K> =>
      !!target && typeof target === "object" && "kind" in target && target.kind === kind;
    const visible = (target: MenuTarget) => matches(target) && (item.when?.(target) ?? true);
    const confirm = (target: MenuTarget) => matches(target) ? item.confirm?.(target) : undefined;
    entries.push({ kind, id, group: item.group, order: item.order, destructive: item.destructive, visible, confirm });
    return {
      id, title: item.title, icon: item.icon, contextual: true, category: "view" as const,
      enabled: ({ payload }) => matches(payload) && visible(payload) && (item.enabled?.(payload) ?? true),
      run: ({ payload }) => matches(payload) && item.run(payload),
    };
  }));
}

export function resolveMenu(target: MenuTarget) {
  return entries.filter((item) => item.kind === target.kind && item.visible(target))
    .sort((a, b) => a.group - b.group || a.order - b.order)
    .map((item) => ({ ...item, confirm: item.confirm(target), disabled: !isActionEnabled(item.id, target) }));
}

const delegate = (cwd: string, prompt = "") => runAction("tasks.delegate", { kind: "prefill", cwd, prompt } satisfies DelegatePrefill);
const open = { id: "open", title: "board.open", group: 0, order: 0, run: (target: Open) => target.open() };
const terminal = { id: "terminal", title: "terminal.open", icon: SquareTerminalIcon, group: 1, order: 2,
  enabled: (target: Terminal) => !target.opening, run: (target: Terminal) => target.terminal() };

register("project", [
  { ...open, title: "sidebar.projectOverview", icon: LayoutDashboardIcon, when: (x) => !!x.project },
  { id: "conversation", title: "projectConversation.open", icon: MessagesSquareIcon, group: 0, order: 1, when: (x) => !!x.project, run: (x) => x.conversation() },
  { id: "delegate", title: "palette.delegate", group: 1, order: 0, when: (x) => !!x.project, run: (x) => delegate(x.cwd) },
  { id: "editor", title: "editor.open", group: 1, order: 1, when: (x) => !!x.project, run: (x) => x.editor() },
  { ...terminal, when: (x) => !!x.project },
  { id: "copy", title: "sidebar.copyPath", icon: CopyIcon, group: 1, order: 3, run: (x) => x.copy(x.cwd) },
  { id: "add", title: "sidebar.addAsProject", icon: FolderPlusIcon, group: 2, order: 0, when: (x) => !x.project, enabled: (x) => !x.adding, run: (x) => x.add() },
  { id: "remove", title: "sidebar.removeProject", icon: FolderXIcon, group: 2, order: 1, destructive: true, when: (x) => !!x.project, run: (x) => x.remove() },
]);
register("task", [
  { id: "rename", title: "task.rename", group: 0, order: 2, run: (x) => x.rename() },
  { id: "review", title: "review.open", group: 0, order: 3, when: (x) => !!x.task.worktree && x.task.worktree.state !== "discarded", run: (x) => x.review() },
  { id: "prompt", title: "task.copyPrompt", group: 1, order: 2, run: (x) => x.copyPrompt() },
  { id: "markdown", title: "export.copy", group: 1, order: 3, run: (x) => x.exportTask("copy") },
  { id: "conversation", title: "export.copyChat", group: 1, order: 4, run: (x) => x.exportTask("copy-chat") },
  { id: "link", title: "export.copyLink", group: 1, order: 5, run: (x) => x.exportTask("link") },
  open,
  { id: "edit", title: "task.editRetry", group: 0, order: 1, run: (x) => runAction("tasks.delegate", x.task) },
  { id: "pin", title: "task.pin", icon: PinIcon, group: 1, order: 0, when: (x) => !x.task.pinned, enabled: (x) => !x.pinning, run: (x) => x.pin() },
  { id: "unpin", title: "task.unpin", icon: PinOffIcon, group: 1, order: 0, when: (x) => !!x.task.pinned, enabled: (x) => !x.pinning, run: (x) => x.pin() },
  { id: "export", title: "export.download", group: 1, order: 1, run: (x) => x.exportTask("download") },
  { id: "retry", title: "task.retry", group: 2, order: 0, when: (x) => bulkApplies("retry", x.task) && !x.task.closed_at, enabled: (x) => !x.pending, run: (x) => x.retry() },
  { id: "delete", title: "task.delete", group: 3, order: 0, destructive: true, when: (x) => bulkApplies("delete", x.task), run: (x) => x.remove() },
  { id: "cancel", title: "task.cancel", confirm: () => "task.cancelConfirm", group: 2, order: 1, destructive: true, when: (x) => bulkApplies("cancel", x.task), enabled: (x) => !x.pending, run: (x) => x.cancel() },
]);
register("session", [
  { id: "resume", title: "session.continue", group: 0, order: 1, when: (x) => !!x.session.cwd && !!x.projectId, run: (x) => x.resume() },
  { id: "markdown", title: "export.copy", group: 1, order: 0, run: (x) => x.markdown() },
  { id: "download", title: "export.download", group: 1, order: 1, run: (x) => x.download() },
  open, { ...terminal, when: (x) => !!x.session.cwd },
  { id: "copy", title: "contextMenu.copyId", icon: CopyIcon, group: 1, order: 3, run: (x) => x.copy(x.session.id) },
]);
register("file", [
  { id: "edit", title: "taskFiles.edit", group: 0, order: 4, when: (x) => !!x.edit, run: (x) => x.edit?.() },
  { id: "diff", title: "taskFiles.diff", group: 0, order: 5, when: (x) => !!x.diff, run: (x) => x.diff?.() },
  open,
  { id: "copy", title: "sidebar.copyPath", icon: CopyIcon, group: 0, order: 1, run: (x) => x.copy(x.path) },
  { id: "ask", title: "taskFiles.ask", group: 0, order: 3, when: (x) => !!x.ask, run: (x) => x.ask?.() },
  { id: "reference", title: "taskFiles.reference", group: 0, order: 2, when: (x) => !!x.reference, run: (x) => x.reference?.() },
  { id: "close", title: "panel.closeTab", group: 1, order: 0, when: (x) => !!x.close, run: (x) => x.close?.() },
]);
register("code", [
  { id: "copy", title: "content.copy", icon: CopyIcon, group: 0, order: 0, run: (x) => x.copy(x.text) },
  { id: "delegate", title: "taskFiles.ask", group: 0, order: 1, run: (x) => delegate(x.cwd ?? "", x.text) },
]);
register("message", [
  { id: "chat", title: "contextMenu.chat", group: 0, order: 3, when: (x) => !!x.chat, run: (x) => x.chat?.() },
  { id: "quote", title: "contextMenu.quote", group: 0, order: 1, when: (x) => !!x.quote, run: (x) => x.quote?.(x.text) },
  { id: "copy", title: "transcript.copyMessage", icon: CopyIcon, group: 0, order: 0, run: (x) => x.copy(x.text) },
  { id: "delegate", title: "palette.delegate", group: 0, order: 2, run: (x) => delegate(x.cwd, x.text) },
]);
register("work", [
  open,
  { id: "copy", title: "contextMenu.copyId", icon: CopyIcon, group: 1, order: 0, run: (x) => x.copy(x.id) },
]);
register("bot", [
  { id: "run", title: "bots.action.ask", group: 0, order: 0, run: (x) => runCommand("bot-run", { botId: x.id }) },
  { id: "edit", title: "bots.action.edit", group: 0, order: 1, run: (x) => runCommand("bot-wizard", { botId: x.id }) },
  { id: "schedule", title: "home.bots.newSchedule", group: 0, order: 2, run: (x) => runCommand("schedule-edit", { botId: x.id }) },
]);
register("tab", [
  { id: "maximize", title: "panel.maximize", group: 0, order: 0, when: (x) => !x.maximized, run: (x) => x.maximize() },
  { id: "restore", title: "panel.restore", group: 0, order: 0, when: (x) => x.maximized, run: (x) => x.maximize() },
  { id: "close", title: "panel.closeTab", confirm: (x) => x.terminal ? "terminal.closeConfirm" : undefined, group: 1, order: 0, destructive: true, run: (x) => x.close() },
]);
