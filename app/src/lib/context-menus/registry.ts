import { CopyIcon, DownloadIcon, ExternalLinkIcon, FileIcon, ForwardIcon, MessageCircleQuestionIcon, MessageSquarePlusIcon, SquareTerminalIcon, TextQuoteIcon, ZoomInIcon, type LucideIcon } from "lucide-react";
import { defineActions, resolveAction, runAction } from "@/lib/actions";
import type { DelegatePrefill } from "@/lib/ask-agent";
import { copyImageFromUrl, saveFromUrl } from "@/lib/image-actions";
import { openExternal } from "@/lib/links";

import type { ActionTarget as MenuTarget, Open } from "@/lib/action-target";
export type { ActionTarget as MenuTarget } from "@/lib/action-target";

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

// A lista de ações é estática. O alvo (inclusive os callbacks) pertence à linha que abriu o menu.
function register<K extends Kind>(kind: K, items: Entry<Target<K>>[]) {
  defineActions(items.map((item) => {
    const id = `context.${kind}.${item.id}`;
    const matches = (target: unknown): target is Target<K> =>
      !!target && typeof target === "object" && "kind" in target && target.kind === kind;
    return {
      id, title: item.title, icon: item.icon, contextual: true, category: "view" as const,
      menu: { kind, group: item.group, order: item.order },
      destructive: item.destructive,
      confirm: ({ payload }) => matches(payload) ? item.confirm?.(payload) : undefined,
      visible: ({ payload }) => matches(payload) && (item.when?.(payload) ?? true),
      enabled: ({ payload }) => matches(payload) && (item.enabled?.(payload) ?? true),
      run: ({ payload }) => matches(payload) && item.run(payload),
    };
  }));
}

const delegate = (cwd: string, prompt = "") => runAction("tasks.delegate", { kind: "prefill", cwd, prompt } satisfies DelegatePrefill);
const open = { id: "open", title: "board.open", group: 0, order: 0, run: (target: Open) => target.open() };

register("file", [
  { id: "view", title: "taskFiles.view", group: 0, order: 4, when: (x) => !!x.view, run: (x) => x.view?.() },
  { id: "diff", title: "taskFiles.diff", group: 0, order: 5, when: (x) => !!x.diff, run: (x) => x.diff?.() },
  open,
  { id: "copy", title: "sidebar.copyPath", icon: CopyIcon, group: 0, order: 1, run: (x) => x.copy(x.path) },
  { id: "ask", title: "taskFiles.ask", group: 0, order: 3, when: (x) => !!x.ask, run: (x) => x.ask?.() },
  { id: "reference", title: "taskFiles.reference", group: 0, order: 2, when: (x) => !!x.reference, run: (x) => x.reference?.() },
  { id: "close", title: "panel.closeTab", group: 1, order: 0, when: (x) => !!x.close, run: (x) => x.close?.() },
  { id: "closeOthers", title: "panel.closeOtherTabs", group: 1, order: 1, when: (x) => !!x.closeOthers, run: (x) => x.closeOthers?.() },
  { id: "closeRight", title: "panel.closeTabsRight", group: 1, order: 2, when: (x) => !!x.closeRight, run: (x) => x.closeRight?.() },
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
register("selection", [
  { id: "copy", title: "content.copy", icon: CopyIcon, group: 0, order: 0, run: (x) => x.copy(x.text) },
  { id: "quote", title: "contextMenu.quote", icon: TextQuoteIcon, group: 0, order: 1, when: (x) => !!x.quote, run: (x) => x.quote?.(x.text) },
  { id: "aside", title: "aside.title", icon: MessageCircleQuestionIcon, group: 1, order: 0, when: (x) => !!x.aside, run: (x) => x.aside?.() },
  { id: "chat", title: "contextMenu.chat", icon: MessageSquarePlusIcon, group: 1, order: 1, run: (x) => x.chat() },
  { id: "delegate", title: "selection.delegate", icon: ForwardIcon, group: 1, order: 2, run: (x) => delegate(x.cwd, x.text) },
  { id: "file", title: "selection.file", icon: FileIcon, group: 2, order: 0, when: (x) => !!x.file, run: (x) => x.file?.() },
  { id: "run", title: "selection.run", icon: SquareTerminalIcon, group: 2, order: 1, when: (x) => !!x.run, run: (x) => x.run?.() },
]);
register("tab", [
  { id: "duplicate", title: "panel.duplicateTerminal", group: 0, order: 0, when: (x) => !!x.duplicate, run: (x) => x.duplicate?.() },
  { id: "restart", title: "panel.restartTerminal", group: 0, order: 1, when: (x) => !!x.restart, run: (x) => x.restart?.() },
  { id: "copyPath", title: "panel.copyPath", icon: CopyIcon, group: 0, order: 2, when: (x) => !!x.copyPath, run: (x) => x.copyPath?.() },
  { id: "maximize", title: "panel.maximize", group: 0, order: 3, when: (x) => !x.maximized, run: (x) => x.maximize() },
  { id: "restore", title: "panel.restore", group: 0, order: 3, when: (x) => x.maximized, run: (x) => x.maximize() },
  { id: "close", title: "panel.closeTab", confirm: (x) => x.terminal ? "terminal.closeConfirm" : undefined, group: 1, order: 0, destructive: true, run: (x) => x.close() },
  { id: "closeOthers", title: "panel.closeOtherTabs", group: 1, order: 1, destructive: true, when: (x) => !!x.closeOthers, run: (x) => x.closeOthers?.() },
  { id: "closeRight", title: "panel.closeTabsRight", group: 1, order: 2, destructive: true, when: (x) => !!x.closeRight, run: (x) => x.closeRight?.() },
]);
register("image", [
  { id: "open", title: "image.enlarge", icon: ZoomInIcon, group: 0, order: 0, run: (x) => x.open() },
  { id: "copy", title: "image.copy", icon: CopyIcon, group: 0, order: 1, run: (x) => { void copyImageFromUrl(x.src); } },
  { id: "save", title: "image.save", icon: DownloadIcon, group: 0, order: 2, run: (x) => saveFromUrl(x.src, x.filename) },
  { id: "copyPath", title: "sidebar.copyPath", icon: CopyIcon, group: 1, order: 0, when: (x) => !!x.path, run: (x) => { if (x.path) x.copy(x.path); } },
  { id: "copyUrl", title: "image.copyUrl", icon: CopyIcon, group: 1, order: 1, when: (x) => !!x.url, run: (x) => { if (x.url) x.copy(x.url); } },
  { id: "openBrowser", title: "workItems.openInBrowser", icon: ExternalLinkIcon, group: 1, order: 2, when: (x) => !!x.url, run: (x) => { if (x.url) void openExternal(x.url); } },
]);

export function targetAction(target: MenuTarget, name: string) {
  const id = `context.${target.kind}.${name}`;
  const props = (surface: "button" | "menu") => {
    const action = resolveAction(id, target, surface);
    return {
      "data-action-id": id,
      "data-agent-confirm": action?.confirm,
      disabled: !action || action.disabled,
      hidden: !action,
    };
  };
  const run = () => { runAction(id, target); };
  return {
    run,
    get button() { return { ...props("button"), onClick: () => { runAction(id, target, "button"); } }; },
    get item() { return { ...props("menu"), onSelect: () => { runAction(id, target, "menu"); } }; },
  };
}
