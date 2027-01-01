import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import type { PlanState } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { useSendMessage } from "@/lib/daemon";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import type { PlanDecision } from "@/lib/orchestration";
import { indexWork, useWorkOverview } from "@/lib/planned-work";
import { Disclosure } from "@/components/Disclosure";

/**
 * O que dá para fazer diante de uma pergunta, sem sair da tela do plano: responder por texto (abre um turno na
 * tarefa que perguntou) e, na pergunta da coordenadora, reabrir uma tarefa aceita. A coordenadora costuma pedir
 * isso porque o daemon não deixa um agent devolver o que o usuário aceitou; reabrir a retoma sozinho. As
 * entregas em revisão já aparecem na lista de pendências, cada uma com o próprio botão. As ações são as do
 * catálogo (`planned.reopen`), com a confirmação delas.
 */
export function PlanAnswer({ plan, need }: { plan: PlanState; need: Extract<PlanDecision, { kind: "answer" }> }) {
  const { t } = useTranslation();
  // No rascunho da tarefa: o link para responder na conversa fica ao lado, e ir até lá não apaga o texto. O rascunho é
  // daquela pergunta: a seguinte começa vazia.
  const [text, setText] = useDraftState(taskDraftScope(need.task), `planAnswer:${need.question ?? ""}`, "");
  const send = useSendMessage();
  const index = indexWork(useWorkOverview().data);
  const accepted = need.lead ? plan.items.filter((item) => item.kind === "task" && item.status === "accepted") : [];
  const submit = () => {
    const message = text.trim();
    if (!message || send.isPending) return;
    send.mutateAsync({ id: need.task, text: message }).then(() => setText(""), () => {});
  };
  return (
    <div className="flex flex-col gap-1.5">
      <Textarea aria-label={t("orch.needs.reply")} placeholder={t("orch.needs.replyPlaceholder")} rows={2} value={text}
        onValueChange={setText} submitShortcut="mod+enter" onSubmit={submit} />
      {send.isError && <p role="alert" className="text-failed">{send.error.message}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <Button onClick={submit} disabled={!text.trim() || send.isPending} className="bg-primary text-primary-fg border-primary">
          {t("orch.needs.send")}
        </Button>
      </div>
      {accepted.length > 0 && (
        <Disclosure className="text-muted-fg" triggerClassName="text-muted-fg p-0 text-[length:inherit] font-normal" summary={t("orch.needs.reopen", { count: accepted.length })}>
          <p className="mt-1">{t("orch.needs.reopenHint")}</p>
          <ul className="mt-1 flex flex-col gap-1">
            {accepted.map((item) => (
              <li key={item.id} className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-fg min-w-0 flex-1 truncate">{item.title}</span>
                <ActionButton id="planned.reopen" target={{ kind: "planned", item, index }} noIcon
                  aria-label={t("orch.needs.reopenItem", { name: item.title })} />
              </li>
            ))}
          </ul>
        </Disclosure>
      )}
    </div>
  );
}
