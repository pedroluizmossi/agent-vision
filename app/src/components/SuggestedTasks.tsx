import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { ArchiveIcon, CornerDownLeftIcon, LightbulbIcon, SquareArrowOutUpRightIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { SuggestionAction, Task, TaskSuggestion } from "@/api";
import { Disclosure } from "@/components/Disclosure";
import { useResolveSuggestion } from "@/lib/daemon";
import { openSuggestions } from "@/lib/suggestions";

/** As tarefas que o agent sugeriu (`suggest_task`): nada acontece sem um clique. */
export function SuggestedTasks({ task, closed }: {
  task: Task;
  /** A conversa não recebe mais mensagens (a worktree foi mesclada, por exemplo): sobra o que não depende dela. */
  closed: boolean;
}) {
  return openSuggestions(task).map((suggestion) => <Suggestion key={suggestion.number} task={task} suggestion={suggestion} closed={closed} />);
}

function Suggestion({ task, suggestion, closed }: { task: Task; suggestion: TaskSuggestion; closed: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const resolve = useResolveSuggestion();
  // O cartão sai da tela assim que a tarefa muda no cache, também quando a ação falha: o daemon publica a sugestão resolvida
  // e, em seguida, aberta de novo. Por isso o resultado sai num aviso, e não no cartão nem no `onSuccess` do `mutate`.
  const act = async (action: SuggestionAction) => {
    const updated = await resolve.mutateAsync({ id: task.id, number: suggestion.number, action }).catch((e: Error) => {
      toast.error(t("suggestion.error", { title: suggestion.title }), { description: e.message });
      return null;
    });
    const made = updated?.suggestions?.find((other) => other.number === suggestion.number)?.task;
    if (updated && action === "save") toast.success(t("suggestion.saved", { title: suggestion.title }));
    if (made && action === "start") {
      toast.success(t("suggestion.started", { title: suggestion.title }), {
        action: { label: t("suggestion.see"), onAction: () => void navigate({ to: "/tasks/$taskId", params: { taskId: made }, search: (s) => s }) },
      });
    }
  };
  return (
    <section aria-label={t("suggestion.label", { title: suggestion.title })} className="border-line flex flex-col gap-1.5 rounded-md border p-2">
      <div className="flex items-start gap-2">
        <LightbulbIcon aria-hidden className="text-primary mt-0.5 size-4 shrink-0" />
        <div className="min-w-0 flex-1">
          <p className="text-muted-fg text-xs">{t("suggestion.heading")}</p>
          <p className="text-sm font-medium break-words">{suggestion.title}</p>
          <p className="text-muted-fg text-xs break-words">{suggestion.reason}</p>
        </div>
        <Button aria-label={t("suggestion.dismiss")} title={t("suggestion.dismiss")} disabled={resolve.isPending} onClick={() => void act("dismiss")}
          className="text-muted-fg hover:text-fg h-6 shrink-0 border-transparent bg-transparent px-1 shadow-none">
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      <Disclosure className="text-xs" triggerClassName="text-muted-fg p-0 text-xs font-normal" summary={t("suggestion.prompt")}>
        <p className="text-muted-fg max-h-40 overflow-y-auto break-words whitespace-pre-line">{suggestion.prompt}</p>
      </Disclosure>
      <div className="flex flex-wrap items-center gap-1.5">
        <Button disabled={resolve.isPending} title={t("suggestion.startHint")} onClick={() => void act("start")} className="h-7 px-2 text-xs">
          <SquareArrowOutUpRightIcon aria-hidden className="size-3.5" /> {t("suggestion.start")}
        </Button>
        {!closed && <Button disabled={resolve.isPending} title={t("suggestion.hereHint")} onClick={() => void act("here")} className="h-7 px-2 text-xs">
          <CornerDownLeftIcon aria-hidden className="size-3.5" /> {t("suggestion.here")}
        </Button>}
        <Button disabled={resolve.isPending} title={t("suggestion.saveHint")} onClick={() => void act("save")} className="h-7 px-2 text-xs">
          <ArchiveIcon aria-hidden className="size-3.5" /> {t("suggestion.save")}
        </Button>
      </div>
    </section>
  );
}
