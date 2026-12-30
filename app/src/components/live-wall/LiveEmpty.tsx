import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { RadioIcon, SendIcon } from "lucide-react";
import { runAction } from "@/lib/actions";

/** Nada rodando: convite para delegar. */
export function LiveEmpty() {
  const { t } = useTranslation();
  return (
    <div className="mx-auto flex max-w-md flex-col items-center gap-3 py-10 text-center">
      <span className="bg-muted text-muted-fg flex size-12 items-center justify-center rounded-pill">
        <RadioIcon aria-hidden className="size-6" />
      </span>
      <h2 className="text-base font-semibold">{t("live.emptyTitle")}</h2>
      <p className="text-muted-fg text-sm">{t("live.emptyText")}</p>
      <Button className="bg-primary text-primary-fg border-primary" onClick={() => runAction("tasks.delegate")}>
        <SendIcon aria-hidden className="size-4" /> {t("live.delegate")}
      </Button>
    </div>
  );
}
