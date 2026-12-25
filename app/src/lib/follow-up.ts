import { panelsAsText } from "@/lib/agent-panel-text";
import type { TFunction } from "i18next";
import type { FileDiff, Task } from "@/api";

const MAX_FILES = 30;
const MAX_SUMMARY = 3000;

/** Prompt de uma tarefa nova que continua esta: pedido, resultado, branch e arquivos alterados. */
export function followUpPrompt(task: Task, files: Pick<FileDiff, "path" | "additions" | "deletions">[], t: TFunction): string {
  const parts = [t("followUp.intro"), "", t("followUp.request"), task.prompt.trim()];
  const summary = panelsAsText(task.summary?.trim() ?? "");
  if (summary) {
    parts.push("", t("followUp.result"), summary.length > MAX_SUMMARY ? `${summary.slice(0, MAX_SUMMARY)}…` : summary);
  }
  if (task.worktree?.state === "active") parts.push("", t("followUp.branch", { branch: task.worktree.branch }));
  if (files.length > 0) {
    parts.push("", t("followUp.files"));
    for (const f of files.slice(0, MAX_FILES)) parts.push(`- ${f.path} (+${f.additions} −${f.deletions})`);
    if (files.length > MAX_FILES) parts.push(t("followUp.moreFiles", { count: files.length - MAX_FILES }));
  }
  parts.push("", t("followUp.next"), "");
  return parts.join("\n");
}
