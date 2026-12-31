import { useTranslation } from "react-i18next";
import { ArrowRightIcon, CircleCheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { WrapUp } from "@/api";

/** O fecho do trabalho (`wrap_up`). Um próximo passo vai para o campo, e só o usuário o envia. */
export function WrapUpCard({ wrapUp, onPick }: { wrapUp: WrapUp; onPick: (step: string) => void }) {
  const { t } = useTranslation();
  return (
    <section aria-label={t("wrapUp.label")} className="border-line flex flex-col gap-1.5 rounded-md border p-2">
      <p className="flex items-start gap-2 text-sm">
        <CircleCheckIcon aria-hidden className="text-completed mt-0.5 size-4 shrink-0" />
        <span className="min-w-0 break-words">{wrapUp.summary}</span>
      </p>
      {wrapUp.next_steps.length > 0 && (
        <div role="group" aria-label={t("wrapUp.next")} className="flex flex-col gap-1">
          <p className="text-muted-fg text-xs">{t("wrapUp.next")}</p>
          {wrapUp.next_steps.map((step) => (
            <Button key={step} title={t("wrapUp.pick")} onClick={() => onPick(step)}
              className="h-auto w-full justify-start gap-2 px-2 py-1.5 text-start text-xs whitespace-normal">
              <ArrowRightIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
              <span className="min-w-0 flex-1 break-words">{step}</span>
            </Button>
          ))}
        </div>
      )}
    </section>
  );
}
