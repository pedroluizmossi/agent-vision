import { useTranslation } from "react-i18next";
import { DownloadIcon } from "lucide-react";
import { attachmentLabel, downloadAttachment } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { PlainButton } from "@/components/PlainButton";

/** O conteúdo do cartão de um anexo binário: o nome, que baixa o arquivo no clique. Nunca abre no navegador. */
export function AttachmentDownload({ taskId, name, className }: { taskId: string; name: string; className?: string }) {
  const { t } = useTranslation();
  const label = attachmentLabel(name);
  const action = t("transcript.downloadAttachment", { name: label });
  return (
    <PlainButton aria-label={action} title={action} onClick={() => void downloadAttachment(taskId, name)}
      className={cx("flex min-w-0 items-center gap-2", className)}>
      <DownloadIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
      <span className="min-w-0 truncate">{label}</span>
    </PlainButton>
  );
}
