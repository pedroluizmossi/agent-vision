import { useTranslation } from "react-i18next";
import type { AssistantAction } from "@/api";

/** O que `pull_publish` leva para fora, inteiro e como texto: quem aprova vê o que vai ser publicado. */
export function AssistantPullPreview({ action }: { action: AssistantAction }) {
  const { t } = useTranslation();
  if (action.tool !== "pull_publish") return null;
  const { pull_number: number, pull_title: title, pull_body: body } = action.arguments as {
    pull_number?: number | null; pull_title?: string | null; pull_body?: string | null;
  };
  const kept = number == null || (title && body) ? null
    : title ? "assistant.pull.bodyKept" : body ? "assistant.pull.titleKept" : "assistant.pull.kept";
  return (
    <div className="flex min-w-0 flex-col gap-2 ps-6 text-xs">
      {title && <div>
        <p className="text-muted-fg">{t("pull.title")}</p>
        <p className="font-medium wrap-anywhere">{title}</p>
      </div>}
      {body && <div>
        <p className="text-muted-fg">{t("pull.body")}</p>
        <div role="region" aria-label={t("pull.body")} tabIndex={0}
          className="border-line bg-surface focus-visible:outline-primary mt-0.5 max-h-64 overflow-y-auto rounded-lg border px-3 py-2 font-mono whitespace-pre-wrap wrap-anywhere focus-visible:outline-2">{body}</div>
      </div>}
      {kept && <p className="text-muted-fg">{t(kept)}</p>}
    </div>
  );
}
