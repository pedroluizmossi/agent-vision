// As mudanças que o assistente pediu, acima do campo da conversa dele (ADR 0039): o que espera o clique do
// usuário, com aprovar e recusar, o nível desta conversa e o registro do que já foi feito. Quem decide o que
// pede clique e quem executa é o daemon; aqui só se mostra a lista e se manda a resposta.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, ChevronRightIcon, ShieldQuestionIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import type { AssistantAction, AssistantLevel, Task } from "@/api";
import { conversationLevel, isAssistantConversation, useAssistantActions, useAssistantSettings, useDecideAssistantAction, useSetConversationLevel } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";

const STATE_TONE: Record<AssistantAction["state"], string> = {
  pending: "text-primary",
  done: "text-completed",
  failed: "text-failed",
  denied: "text-muted-fg",
  expired: "text-muted-fg",
};
const DEFAULT = "default";

export function AssistantActions({ task }: { task: Task }) {
  const { t } = useTranslation();
  const actions = useAssistantActions(task.id, true).data ?? [];
  const decide = useDecideAssistantAction(task.id);
  const pending = actions.filter((action) => action.state === "pending");
  const settled = actions.filter((action) => action.state !== "pending").reverse();
  const answer = (action: AssistantAction, approve: boolean) =>
    decide.mutate({ action, approve }, { onError: (e) => void toast.error(t("assistant.decideError"), { description: e.message }) });
  return (
    <section aria-label={t("assistant.actions.title")} className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-muted-fg text-xs font-medium">
          {pending.length > 0 ? t("assistant.actions.pending", { count: pending.length, formatted: count(pending.length) }) : t("assistant.actions.title")}
        </h3>
        {/* O nível é da conversa do assistente; na que só o chamou, ele se muda lá. */}
        {isAssistantConversation(task) && <ConversationLevel task={task} />}
      </div>
      {pending.length > 0 && (
        <ul aria-label={t("assistant.actions.pendingList")} className="flex flex-col gap-1.5">
          {pending.map((action) => (
            <li key={action.id} className={cx("flex flex-col gap-1.5 rounded-lg border p-2.5 text-sm",
              action.guarded ? "border-failed/40 bg-failed/5" : "border-primary/40 bg-primary/5")}>
              <div className="flex min-w-0 items-start gap-2">
                {action.guarded
                  ? <TriangleAlertIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
                  : <ShieldQuestionIcon aria-hidden className="text-primary mt-0.5 size-4 shrink-0" />}
                <p className="min-w-0 flex-1 break-words">{action.summary}</p>
              </div>
              {action.guarded && <p className="text-failed ps-6 text-xs font-medium">{t("assistant.actions.guarded")}</p>}
              {action.reason && <p className="text-muted-fg ps-6 text-xs">{t("assistant.actions.reason", { reason: action.reason })}</p>}
              <div className="flex gap-1.5 ps-6">
                <Button disabled={decide.isPending} onClick={() => answer(action, true)}
                  className={cx("h-7 gap-1 px-2 text-xs", action.guarded && "text-failed")}
                  aria-label={t("assistant.actions.approveNamed", { summary: action.summary })}>
                  <CheckIcon aria-hidden className="size-3.5" />{t("assistant.actions.approve")}
                </Button>
                <Button disabled={decide.isPending} onClick={() => answer(action, false)}
                  className="text-muted-fg h-7 gap-1 border-transparent bg-transparent px-2 text-xs shadow-none"
                  aria-label={t("assistant.actions.denyNamed", { summary: action.summary })}>
                  <XIcon aria-hidden className="size-3.5" />{t("assistant.actions.deny")}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {settled.length > 0 && (
        <Collapsible>
          <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex items-center gap-1 text-xs">
            <ChevronRightIcon aria-hidden className="size-3 shrink-0 group-data-open:rotate-90" />
            {t("assistant.actions.history", { count: settled.length, formatted: count(settled.length) })}
          </CollapsibleTrigger>
          <CollapsiblePanel>
            <ul aria-label={t("assistant.actions.historyList")} className="flex flex-col gap-1 pt-1.5 text-xs">
              {settled.map((action) => (
                <li key={action.id} className="flex min-w-0 items-baseline gap-2" title={action.result ?? undefined}>
                  <span className={cx("shrink-0 font-medium", STATE_TONE[action.state])}>
                    {t(action.state === "done" && action.decided_by === "level" ? "assistant.state.auto" : `assistant.state.${action.state}`)}
                  </span>
                  <span className="min-w-0 truncate">{action.summary}</span>
                </li>
              ))}
            </ul>
          </CollapsiblePanel>
        </Collapsible>
      )}
    </section>
  );
}

/** O nível só desta conversa: o padrão do daemon, perguntar ou total. */
function ConversationLevel({ task }: { task: Task }) {
  const { t } = useTranslation();
  const fallback = useAssistantSettings().data?.level;
  const own = conversationLevel(task);
  const save = useSetConversationLevel(task.id);
  const items = [
    { value: DEFAULT, label: fallback ? t("assistant.level.default", { level: t(`assistant.level.${fallback}`) }) : t("assistant.level.defaultUnknown") },
    { value: "full", label: t("assistant.level.full") },
    { value: "ask", label: t("assistant.level.ask") },
  ];
  return (
    <Select
      value={own ?? DEFAULT}
      items={items}
      onValueChange={(value) => {
        if (typeof value !== "string") return;
        save.mutate(value === DEFAULT ? null : (value as AssistantLevel), {
          onError: (e) => void toast.error(t("assistant.level.error"), { description: e.message }),
        });
      }}
    >
      <SelectTrigger aria-label={t("assistant.level.label")} title={t("assistant.level.label")} disabled={save.isPending}
        className="text-muted-fg h-6 gap-1 border-transparent bg-transparent px-1.5 text-xs shadow-none hover:bg-muted">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}
