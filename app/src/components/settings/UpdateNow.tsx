import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { updateQuery, updater, useUpdate } from "@/lib/update";
import { InlineField, type CustomProps } from "./custom";

/** A versão em uso e a procura na hora. Com a procura automática desligada, só pergunta no clique. */
export function UpdateNow({ settings, label, description }: CustomProps) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [asked, setAsked] = useState(false);
  const { status, latest, app, daemon } = useUpdate(settings.updateCheck || asked);
  const check = useMutation({
    mutationFn: () => api.update(true),
    onSuccess: (data) => {
      client.setQueryData(updateQuery.queryKey, data);
      setAsked(true);
    },
  });
  const data = status.data;
  const failed = check.error?.message ?? data?.error;
  return (
    <InlineField label={label} description={description}>
      <div className="flex flex-wrap items-center justify-end gap-2">
        <span role="status" className={failed ? "text-failed text-sm" : "text-muted-fg text-sm"} title={failed ?? undefined}>
          {data?.enabled === false ? t("update.off")
            : failed ? t("update.checkFailed")
            : latest && !app && !daemon ? t("update.upToDate", { version: latest }) : null}
        </span>
        {(app || daemon) && <Button data-variant="solid" onClick={() => updater.setOpen(true)}>{t("update.see", { version: latest })}</Button>}
        <Button disabled={check.isPending || data?.enabled === false} onClick={() => check.mutate()}>
          {t(check.isPending ? "update.checking" : "update.check")}
        </Button>
      </div>
    </InlineField>
  );
}
