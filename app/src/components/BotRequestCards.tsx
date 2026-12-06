import { useMemo } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { Button } from "@ui-sdk/react/button";
import { isSettled, type Task } from "@/api";
import { useBots, useCancelTask, useDiscardWorktree, useMergeWorktree, useTaskTree } from "@/lib/daemon";
import { EntityAvatar } from "./EntityAvatar";
import { StatusDot } from "./StatusBadge";

/** Quantos pedidos a bots a conversa mostra de uma vez: os mais novos. */
const SHOWN = 3;
/** Caracteres do resumo do resultado no cartão. */
const SUMMARY = 220;

const ACTION = "text-muted-fg hover:text-fg h-auto border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none";

/** Os pedidos a bots que nasceram como subtarefas desta conversa (`meta` `bot.id`), os mais novos por último. */
export function botRequests(tree: readonly Task[], parent: string): Task[] {
  return tree
    .filter((other) => other.parent_id === parent && other.meta?.["bot.id"])
    .sort((a, b) => a.created_at.localeCompare(b.created_at));
}

/**
 * Os pedidos a bots feitos nesta conversa (`@bot`, issue #57): as execuções que nasceram como subtarefas dela, com o
 * andamento ao vivo, o resumo do resultado, o link da tarefa e as ações (cancelar, responder ao bot, mesclar ou
 * descartar a worktree). O resultado de cada uma volta à conversa pela entrega do daemon (ADR 0022); as regras das
 * ações são do daemon, o cartão só pede.
 */
export function BotRequestCards({ task, onReply }: { task: Task; onReply?: (run: Task, bot: string) => void }) {
  const { t } = useTranslation();
  const tree = useTaskTree(task).data;
  const requests = useMemo(() => botRequests(tree ?? [], task.id).slice(-SHOWN), [tree, task.id]);
  const bots = useBots(requests.length > 0).data;
  const cancel = useCancelTask();
  const merge = useMergeWorktree();
  const discard = useDiscardWorktree();
  if (!requests.length) return null;
  const run = (action: Promise<unknown>) =>
    void action.catch((e: unknown) => toast.error(t("bots.request.actionError"), { description: e instanceof Error ? e.message : String(e) }));
  return (
    <ul aria-label={t("bots.request.list")} className="flex flex-col gap-1">
      {requests.map((request) => {
        const id = request.meta?.["bot.id"];
        const bot = bots?.find((b) => b.id === id);
        const name = bot?.name ?? request.meta?.["bot.name"] ?? t("botOrigin.unknownBot");
        const settled = isSettled(request.status);
        const summary = settled && request.summary ? clip(request.summary) : null;
        const worktree = settled && request.worktree?.state === "active";
        return (
          <li key={request.id} aria-label={t("bots.request.title", { bot: name })}
            className="border-line bg-muted flex min-w-0 flex-col gap-1 rounded-md border px-2 py-1.5 text-sm">
            <div className="flex min-w-0 items-center gap-2">
              <EntityAvatar avatar={bot?.avatar} name={name} size="xs" />
              <span className="min-w-0 flex-1 truncate">
                <span className="font-medium">{t("bots.request.title", { bot: name })}</span>
                {request.title && <span className="text-muted-fg"> · {request.title.replace(`${name}: `, "")}</span>}
              </span>
              <span className="text-muted-fg inline-flex shrink-0 items-center gap-1.5 text-xs">
                <StatusDot status={request.status} />
                {t(settled ? "bots.request.done" : "bots.request.working", { status: t(`task.status.${request.status}`) })}
              </span>
            </div>
            {summary && <p className="text-muted-fg line-clamp-3 text-xs break-words whitespace-pre-wrap">{summary}</p>}
            <div className="flex flex-wrap items-center gap-1">
              <Link to="/tasks/$taskId" params={{ taskId: request.id }} className="px-1.5 text-xs underline-offset-2 hover:underline">
                {t("bots.request.open")}
              </Link>
              {!settled && (
                <Button className={ACTION} disabled={cancel.isPending} onClick={() => run(cancel.mutateAsync(request.id))}>
                  {t("bots.request.cancel")}
                </Button>
              )}
              {settled && onReply && request.session_id && (
                <Button className={ACTION} onClick={() => onReply(request, name)}>{t("bots.request.reply")}</Button>
              )}
              {worktree && (
                <>
                  <Button className={ACTION} disabled={merge.isPending} onClick={() => run(merge.mutateAsync(request.id))}>
                    {t("bots.request.merge")}
                  </Button>
                  <Button className={ACTION} disabled={discard.isPending} onClick={() => run(discard.mutateAsync(request.id))}>
                    {t("bots.request.discard")}
                  </Button>
                </>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}

function clip(text: string): string {
  const flat = text.trim();
  return flat.length > SUMMARY ? `${flat.slice(0, SUMMARY)}…` : flat;
}
