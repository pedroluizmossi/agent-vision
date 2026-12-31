import { useTranslation } from "react-i18next";
import type { AssistantAction } from "@/api";
import { dateTimeShort } from "@/lib/format";

/** O campo que leva o texto a um agent, por ferramenta. */
const TEXT_FIELD: Record<string, string> = { task_delegate: "prompt", task_message: "text", schedule_save: "prompt", preference_save: "text" };
/** O resumo do cartão já mostra uma linha só, até aqui. */
const SHOWN_IN_SUMMARY = 160;

/** O pedido que vai a um agent, inteiro: o resumo do cartão só mostra o começo. Num agendamento, também a primeira vez. */
export function AssistantRequestPreview({ action }: { action: AssistantAction }) {
  const { t } = useTranslation();
  const values = action.arguments as Record<string, unknown>;
  const text = String(values[TEXT_FIELD[action.tool] ?? ""] ?? "").trim();
  const more = !values.plan && (text.includes("\n") || text.length > SHOWN_IN_SUMMARY);
  const next = action.tool === "schedule_save" && typeof values.next_run === "string" ? values.next_run : null;
  if (!more && !next) return null;
  return (
    <div className="flex min-w-0 flex-col gap-1 ps-6 text-xs">
      {next && <p className="text-muted-fg">{t("assistant.request.next", { when: dateTimeShort(next) })}</p>}
      {more && <div role="region" aria-label={t("assistant.request.text")} tabIndex={0}
        className="border-line bg-surface focus-visible:outline-primary max-h-48 overflow-y-auto rounded-lg border px-3 py-2 whitespace-pre-wrap wrap-anywhere focus-visible:outline-2">{text}</div>}
    </div>
  );
}
