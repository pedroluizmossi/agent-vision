import { useTranslation } from "react-i18next";
import type { AssistantAction } from "@/api";
import { isPlanProposal } from "@/lib/assistant";
import { dateTimeShort } from "@/lib/format";

/** O campo que leva o texto a um agent, por ferramenta. */
const TEXT_FIELD: Record<string, string> = {
  task_delegate: "prompt", task_message: "text", schedule_save: "prompt", preference_save: "text", question_answer: "answer",
};
/** O resumo do cartão traz só o começo do texto (`MAX_SUMMARY_TEXT`, no core) e de cada entrada de um workflow. */
const SHOWN_IN_SUMMARY = 100;
const SHOWN_OF_INPUT = 60;
const cut = (text: string, max: number) => text.includes("\n") || text.length > max;

/** O texto inteiro da mudança, se o resumo não o traz todo. */
function hiddenText(action: AssistantAction): string | null {
  const values = action.arguments as Record<string, unknown>;
  if (action.tool === "service_create") {
    // Os dois comandos que vão rodar na máquina.
    const commands = [values.prepare, values.command].map((command) => String(command ?? "").trim()).filter(Boolean);
    return commands.some((command) => cut(command, SHOWN_IN_SUMMARY)) ? commands.join("\n\n") : null;
  }
  if (action.tool === "workflow_run") {
    const inputs = Object.entries((values.inputs ?? {}) as Record<string, unknown>).map(([id, value]) => [id, String(value ?? "").trim()] as const);
    return inputs.some(([, value]) => cut(value, SHOWN_OF_INPUT)) ? inputs.map(([id, value]) => `${id}: ${value}`).join("\n\n") : null;
  }
  const text = String(values[TEXT_FIELD[action.tool] ?? ""] ?? "").trim();
  // A proposta de um plano já mostra o pedido dela na prévia. Sem plano, o daemon manda a lista vazia.
  return !isPlanProposal(action) && cut(text, SHOWN_IN_SUMMARY) ? text : null;
}

/** O resumo, sem o começo do texto que o cartão mostra inteiro logo abaixo. */
export function requestTitle(action: AssistantAction): string {
  if (!TEXT_FIELD[action.tool]) return action.summary;
  const start = hiddenText(action)?.split("\n", 1)[0]?.trim().slice(0, 40);
  const at = start ? action.summary.lastIndexOf(start) : -1;
  return at > 0 ? action.summary.slice(0, at).replace(/[\s:]+$/, "") : action.summary;
}

/** O que vai a um agent ou roda na máquina, inteiro: ninguém aprova sem ver. Num agendamento, também a primeira vez. */
export function AssistantRequestPreview({ action }: { action: AssistantAction }) {
  const { t } = useTranslation();
  const { next_run: when } = action.arguments as { next_run?: unknown };
  const next = action.tool === "schedule_save" && typeof when === "string" ? when : null;
  const text = hiddenText(action);
  if (!text && !next) return null;
  return (
    <div className="flex min-w-0 flex-col gap-1 ps-6 text-xs">
      {next && <p className="text-muted-fg">{t("assistant.request.next", { when: dateTimeShort(next) })}</p>}
      {text && <div role="region" aria-label={t("assistant.request.text")} tabIndex={0}
        className="border-line bg-surface focus-visible:outline-primary max-h-[min(12rem,18dvh)] overflow-y-auto rounded-lg border px-3 py-2 whitespace-pre-wrap wrap-anywhere focus-visible:outline-2">{text}</div>}
    </div>
  );
}
