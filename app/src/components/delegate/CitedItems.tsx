import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { LinkIcon, XIcon } from "lucide-react";
import { WorkItemLink } from "@/components/WorkItems";
import { MAX_RELATED, itemLabelFromUrl } from "@/lib/work-items";
import type { DelegateForm } from "./use-delegate-form";
import { defineControl } from "@/lib/control-actions";

const removeRelatedAction = defineControl("citedItems.removeRelated", "taskSource.removeRelated");
const linkAction = defineControl("citedItems.link", "contextMenu.actions");


/** Quantos itens citados ganham botão; um texto colado pode citar dezenas. */
const SHOWN = 5;

/** As referências escolhidas e o aviso dos itens citados que ainda não estão vinculados. */
export function CitedItems({ form }: { form: DelegateForm }) {
  const { t } = useTranslation();
  const { fields, cited, linking } = form;
  const shown = cited.slice(0, SHOWN);
  const full = fields.source != null && fields.related.length >= MAX_RELATED;
  return (
    <>
      {fields.related.length > 0 && (
        <ul aria-label={t("taskSource.related")} className="flex flex-col gap-1 text-sm">
          {fields.related.map((ref) => (
            <li key={`${ref.provider} ${ref.id}`} className="flex min-w-0 items-center gap-1">
              <WorkItemLink source={ref} className="flex-1" />
              <Button aria-label={t("taskSource.removeRelated", { id: ref.id })} {...removeRelatedAction.button(() => form.removeRelated(ref))}
                className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none">
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {shown.length > 0 && !form.checkingSource && (
        <div className="flex flex-wrap items-center gap-2">
          <p role="status" className={fields.source ? "text-muted-fg text-xs" : "text-failed text-xs"}>
            {t(fields.source ? "workItems.otherItems" : "workItems.unlinkedItems", {
              count: shown.length,
              items: shown.map((item) => itemLabelFromUrl(item.label)).join(", "),
            })}
          </p>
          {shown.map((item) => item.link && (
            <Button key={item.url} className="h-auto px-2 py-0.5 text-xs"
              {...linkAction.button(() => void form.linkCited(item), { disabled: linking !== null || full })}>
              <LinkIcon aria-hidden className="size-3.5" />
              {t(fields.source ? "workItems.linkReference" : "workItems.linkCited", { item: item.label })}
            </Button>
          ))}
        </div>
      )}
    </>
  );
}
