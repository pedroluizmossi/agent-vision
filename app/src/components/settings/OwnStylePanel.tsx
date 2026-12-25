import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CopyButton } from "@/components/CopyButton";
import { useAppearance, useChangeAppearance } from "@/lib/custom-style";

/** O arquivo do estilo próprio (ADR 0067): onde está, voltar uma versão e remover. */
export function OwnStylePanel() {
  const { t } = useTranslation();
  const { data } = useAppearance();
  const change = useChangeAppearance();
  if (!data) return null;
  const run = (what: { undo: true } | { css: string }) =>
    change.mutate(what, { onError: (e) => toast.error(t("customStyle.error"), { description: e.message }) });
  return (
    <div className="flex flex-col gap-2 text-sm">
      <h4 className="font-medium">{t("customStyle.file")}</h4>
      <p className="text-muted-fg">{t("customStyle.fileHint")}</p>
      <p className="flex min-w-0 items-center gap-1">
        <code className="min-w-0 truncate font-mono text-xs" title={data.file}>{data.file}</code>
        <CopyButton text={data.file} label={t("customStyle.copyPath")} />
      </p>
      {data.problem ? <p role="alert" className="text-failed">{t("customStyle.problem", { reason: data.problem })}</p>
        : !data.css && <p className="text-muted-fg">{t("customStyle.empty")}</p>}
      <div className="flex flex-wrap gap-2">
        <Button disabled={!data.can_undo || change.isPending} onClick={() => run({ undo: true })}>{t("customStyle.back")}</Button>
        <Button disabled={(!data.css && !data.problem) || change.isPending} onClick={() => run({ css: "" })}>{t("customStyle.remove")}</Button>
      </div>
    </div>
  );
}
