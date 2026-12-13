import { useCallback, useMemo, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { XIcon } from "lucide-react";
import { toast } from "@ui-sdk/react/toast";
import { Button } from "@ui-sdk/react/button";
import { isIdle, isSettled, type Bot, type Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useBots, useCancelTask, useDiscardWorktree, useMergeWorktree, useTaskTree } from "@/lib/daemon";
import type { TimelineItem } from "@/lib/transcript-extras";
import { EntityAvatar } from "./EntityAvatar";
import { StatusDot } from "./StatusBadge";
import { defineControl } from "@/lib/control-actions";

const hideAction = defineControl("botRequestCards.hide", "bots.request.hide");
const cancelAction = defineControl("botRequestCards.cancel", "bots.request.cancel");
const replyAction = defineControl("botRequestCards.reply", "bots.request.reply");
const mergeAction = defineControl("botRequestCards.merge", "bots.request.merge");
const discardAction = defineControl("botRequestCards.discard", "bots.request.discard");


/** Caracteres do resumo do resultado no cartão. */
const SUMMARY = 220;
/** Pedidos escondidos lembrados (os mais recentes): é só preferência de exibição. */
const HIDDEN_MAX = 200;
const HIDDEN_KEY = "av.hiddenBotRequests";

const ACTION = "text-muted-fg hover:text-fg h-auto border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none";

/** "Responder ao bot": o próximo `@<bot>` da conversa `task` continua a execução `id` em vez de abrir outra. */
export interface BotContinuation {
  task: string;
  id: string;
  botId: string;
  name: string;
}

/** Os pedidos a bots que nasceram como subtarefas desta conversa (`meta` `bot.id`), os mais novos por último. */
export function botRequests(tree: readonly Task[], parent: string): Task[] {
  return tree
    .filter((other) => other.parent_id === parent && other.meta?.["bot.id"])
    .sort((a, b) => a.created_at.localeCompare(b.created_at));
}

/**
 * Os pedidos a bots feitos nesta conversa (`@bot`, issue #57) para quem monta a conversa: `extras` vai ao `Transcript`
 * (cada pedido no horário em que foi feito, menos os escondidos), e `continuing` ao `Composer` ("Responder ao bot" põe
 * `@<bot>` no campo e faz o próximo pedido continuar a mesma execução). Responder só com a conversa aceitando mensagem.
 */
export function useBotRequests(task: Task, closed: boolean, setText: (text: string) => void) {
  const [continuing, setContinuing] = useState<BotContinuation | null>(null);
  const extras = useBotRequestItems(task, canReply(task, closed) ? (run, name) => {
    const botId = run.meta?.["bot.id"];
    if (!botId) return;
    setContinuing({ task: task.id, id: run.id, botId, name });
    setText(`@${name} `);
  } : undefined);
  return { extras, continuing, setContinuing };
}

/** Os pedidos como itens do histórico (`lib/transcript-extras.ts`), menos os que o usuário escondeu. */
function useBotRequestItems(task: Task, onReply?: (run: Task, bot: string) => void): TimelineItem<ReactNode>[] {
  const tree = useTaskTree(task).data;
  const requests = useMemo(() => botRequests(tree ?? [], task.id), [tree, task.id]);
  const [hidden, setHidden] = usePersistentState<string[]>(HIDDEN_KEY, []);
  const hide = useCallback(
    (id: string) => setHidden((list) => [...list.filter((other) => other !== id), id].slice(-HIDDEN_MAX)),
    [setHidden],
  );
  const shown = requests.filter((request) => !hidden.includes(request.id));
  const bots = useBots(shown.length > 0).data;
  return shown.map((request) => {
    const id = request.meta?.["bot.id"];
    const bot = bots?.find((b) => b.id === id);
    return {
      key: `bot-request-${request.id}`,
      at: request.created_at,
      node: <BotRequestCard request={request} avatar={bot?.avatar} name={bot?.name} onReply={onReply} onHide={() => hide(request.id)} />,
    };
  });
}

/** Se a conversa aceita mensagem (e, então, "Responder ao bot"). A mesma regra do `Composer`. */
function canReply(task: Task, closed: boolean): boolean {
  return !closed && (task.session_id != null || !isIdle(task.status));
}

/**
 * Um pedido a bot, com o andamento ao vivo, o resumo do resultado, o link da tarefa e as ações (cancelar, responder ao
 * bot, mesclar ou descartar a worktree, esconder). O resultado volta à conversa pela entrega do daemon (ADR 0022); as
 * regras das ações são do daemon, o cartão só pede.
 */
function BotRequestCard({ request, avatar, name: botName, onReply, onHide }: {
  request: Task;
  avatar?: Bot["avatar"];
  name?: string;
  onReply?: (run: Task, bot: string) => void;
  onHide: () => void;
}) {
  const { t } = useTranslation();
  const cancel = useCancelTask();
  const merge = useMergeWorktree();
  const discard = useDiscardWorktree();
  const run = (action: Promise<unknown>) =>
    void action.catch((e: unknown) => toast.error(t("bots.request.actionError"), { description: e instanceof Error ? e.message : String(e) }));
  const name = botName ?? request.meta?.["bot.name"] ?? t("botOrigin.unknownBot");
  const settled = isSettled(request.status);
  const summary = settled && request.summary ? clip(request.summary) : null;
  const worktree = settled && request.worktree?.state === "active";
  return (
    <article aria-label={t("bots.request.title", { bot: name })}
      className="border-line bg-muted flex min-w-0 flex-col gap-1 rounded-md border px-2 py-1.5 text-sm">
      <div className="flex min-w-0 items-center gap-2">
        <EntityAvatar avatar={avatar} name={name} size="xs" />
        <span className="min-w-0 flex-1 truncate">
          <span className="font-medium">{t("bots.request.title", { bot: name })}</span>
          {request.title && <span className="text-muted-fg"> · {request.title.replace(`${name}: `, "")}</span>}
        </span>
        {/* O status encolhe junto com o título: na coluna estreita, nenhum dos dois some. */}
        <span className="text-muted-fg flex max-w-[50%] min-w-0 items-center gap-1.5 text-xs">
          <StatusDot status={request.status} />
          <span className="min-w-0 truncate">
            {t(settled ? "bots.request.done" : "bots.request.working", { status: t(`task.status.${request.status}`) })}
          </span>
        </span>
        <Button className={`${ACTION} shrink-0`} aria-label={t("bots.request.hide")} title={t("bots.request.hide")} {...hideAction.button(onHide)}>
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      {summary && <p className="text-muted-fg line-clamp-3 text-xs break-words whitespace-pre-wrap">{summary}</p>}
      <div className="flex flex-wrap items-center gap-1">
        <Link to="/tasks/$taskId" params={{ taskId: request.id }} className="px-1.5 text-xs underline-offset-2 hover:underline">
          {t("bots.request.open")}
        </Link>
        {!settled && (
          <Button className={ACTION} {...cancelAction.button(() => run(cancel.mutateAsync(request.id)), { disabled: cancel.isPending })}>
            {t("bots.request.cancel")}
          </Button>
        )}
        {settled && onReply && request.session_id && (
          <Button className={ACTION} {...replyAction.button(() => onReply(request, name))}>{t("bots.request.reply")}</Button>
        )}
        {worktree && (
          <>
            <Button className={ACTION} {...mergeAction.button(() => run(merge.mutateAsync(request.id)), { disabled: merge.isPending })}>
              {t("bots.request.merge")}
            </Button>
            <Button className={ACTION} {...discardAction.button(() => run(discard.mutateAsync(request.id)), { disabled: discard.isPending })}>
              {t("bots.request.discard")}
            </Button>
          </>
        )}
      </div>
    </article>
  );
}

function clip(text: string): string {
  const flat = text.trim();
  return flat.length > SUMMARY ? `${flat.slice(0, SUMMARY)}…` : flat;
}
