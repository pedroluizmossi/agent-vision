// Os anexos de um pedido.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { FileTextIcon } from "lucide-react";
import type { Attachment } from "@/api";
import { AttachmentDownload } from "@/components/AttachmentDownload";
import { ImageNumber } from "@/components/ComposerParts";
import { GifImage } from "@/components/GifImage";
import { attachmentImage, ImageViewer, useGallery } from "@/components/ImageViewer";
import { ActionMenu, copyText } from "@/components/menus/ActionMenu";
import { PlainButton } from "@/components/PlainButton";
import { attachmentLabel, canOpenInTab, isDownloadOnly, isImage, useAttachment } from "@/lib/attachments";
import { cx } from "@/lib/cx";

/** As imagens que o usuário anexou, para o visualizador. */
export const userImages = (taskId: string, attachments: Attachment[]) =>
  attachments.filter((a) => isImage(a.mime)).map((a) => attachmentImage(taskId, a.name, attachmentLabel(a.name)));

/** Os anexos de uma mensagem do usuário (ou, com o id dela em `taskId`, de uma execução de workflow). As imagens abrem no
 * visualizador, que passa pelas outras da conversa. */
export function UserAttachments({ taskId, attachments, className = "max-w-[85%] justify-end" }: { taskId: string; attachments: Attachment[]; className?: string }) {
  const gallery = useGallery();
  const [open, setOpen] = useState<number | null>(null);
  const images = userImages(taskId, attachments);
  const imageProps = (attachment: Attachment) => {
    const at = images.findIndex((image) => image.attachment?.name === attachment.name);
    return { number: at + 1, viewerKey: images[at]?.key, onOpen: () => (gallery ? gallery.open(images[at]!) : setOpen(at)) };
  };
  return (
    <>
      <ul className={cx("flex flex-wrap gap-2", className)}>
        {attachments.map((a) => (
          <AttachmentImage key={a.name} taskId={taskId} attachment={a} {...imageProps(a)} />
        ))}
      </ul>
      {!gallery && <ImageViewer images={images} at={open} onMove={setOpen} />}
    </>
  );
}

/** Arquivo anexado a um pedido: imagem em miniatura (abre o visualizador), o resto como cartão com o nome, que abre
 * numa aba nova ou, se for binário, baixa. Uma imagem que o navegador não desenha (AVIF num WebKitGTK antigo) vira o
 * cartão. */
function AttachmentImage({ taskId, attachment, number, viewerKey, onOpen }: { taskId: string; attachment: Attachment; /** A posição entre as imagens da mensagem. */ number: number; viewerKey?: string; onOpen: () => void }) {
  const { t } = useTranslation();
  // O binário só é buscado no clique.
  const { url, type, blob } = useAttachment(taskId, attachment.name, !isDownloadOnly(attachment.mime));
  const [broken, setBroken] = useState(false);
  const label = attachmentLabel(attachment.name);
  if (isDownloadOnly(type ?? attachment.mime)) {
    return <li className="border-line bg-muted flex h-12 max-w-64 rounded-lg border text-sm"><AttachmentDownload taskId={taskId} name={attachment.name} className="px-3" /></li>;
  }
  if (!isImage(attachment.mime) || broken) {
    return (
      <li className="border-line bg-muted flex h-12 max-w-64 items-center gap-2 rounded-lg border px-3 text-sm">
        <FileTextIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        {url && canOpenInTab(type)
          ? <a href={url} target="_blank" rel="noreferrer" className="min-w-0 truncate" aria-label={t("transcript.openAttachment", { name: label })}>{label}</a>
          : <span className="min-w-0 truncate">{label}</span>}
      </li>
    );
  }
  return (
    <li data-viewer-key={viewerKey} className="border-line bg-muted relative size-24 overflow-hidden rounded-lg border">
      <ImageNumber number={number} />
      {url && (
        <ActionMenu target={{ kind: "image", src: url, filename: label, path: attachment.path, open: onOpen, copy: copyText }}>
          <GifImage
            src={url}
            blob={blob}
            hint={attachment.name}
            alt={label}
            compact
            onError={() => setBroken(true)}
            wrapperClassName="block size-full"
            className="size-full object-cover"
            renderTrigger={(media) => (
              <PlainButton onClick={onOpen} className="block size-full cursor-zoom-in"
                aria-label={t("transcript.viewAttachment", { name: label })} title={t("transcript.viewAttachment", { name: label })}>
                {media}
              </PlainButton>
            )}
          />
        </ActionMenu>
      )}
    </li>
  );
}
