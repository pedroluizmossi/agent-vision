import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { VersionTable } from "@/components/VersionTable";
import { updater, useUpdate, useUpdateCheck } from "@/lib/update";
import { InlineField, type CustomProps } from "./custom";

/** As versões em uso e a procura na hora. Com a procura automática desligada, só pergunta no clique. */
export function UpdateNow({ settings, label, description }: CustomProps) {
  const { t } = useTranslation();
  const { status, latest, app, daemon } = useUpdate(settings.updateCheck);
  const check = useUpdateCheck();
  const data = status.data;
  const failed = check.error?.message ?? data?.error;
  return (
    <InlineField label={label} description={description}>
      <div className="flex flex-col items-end gap-2">
        <VersionTable latest={latest} />
        <div className="flex flex-wrap items-center justify-end gap-2">
          <span role="status" className={failed ? "text-failed text-sm" : "text-muted-fg text-sm"} title={failed ?? undefined}>
            {data?.enabled === false ? t("update.off")
              : failed ? t("update.checkFailed")
              : latest && !app && !daemon ? t("news.current") : null}
          </span>
          {(app || daemon) && <Button data-variant="solid" onClick={() => updater.setOpen(true)}>{t("update.see", { version: latest })}</Button>}
          <Button disabled={check.isPending || data?.enabled === false} onClick={() => check.mutate()}>
            {t(check.isPending ? "update.checking" : "update.check")}
          </Button>
        </div>
      </div>
    </InlineField>
  );
}
