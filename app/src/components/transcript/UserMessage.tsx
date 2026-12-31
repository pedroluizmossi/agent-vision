// O pedido do usuário e os anexos dele.

import { memo, useMemo, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { FileTextIcon } from "lucide-react";
import { agentNotes } from "@/lib/agent-messages";
import { splitCommandResults } from "@/lib/command-results";
import { cx } from "@/lib/cx";
import { daemonNote } from "@/lib/daemon-notes";
import { attachmentLabel, canOpenInTab, isDownloadOnly, isImage, useAttachment } from "@/lib/attachments";
import { AttachmentDownload } from "@/components/AttachmentDownload";
import { SentCommands } from "@/components/CommandResults";
import { ImageNumber } from "@/components/ComposerParts";
import { splitScreen } from "@/lib/screen-line";
import { metadataOf } from "@/lib/transcript";
import type { Attachment } from "@/api";
import { ActionMenu, copyText } from "@/components/menus/ActionMenu";
import { MessageButtons, MessageMenu } from "@/components/PluginSurfaces";
import { RewindButton } from "@/components/RewindMessage";
import { attachmentImage, ImageViewer, useGallery } from "@/components/ImageViewer";
import { RememberThis } from "@/components/rules/RememberThis";
import { isChosenOption } from "@/lib/rules";
import { GifImage } from "@/components/GifImage";
import { type AgentLink, MessageTime } from "./transcript-parts";
import { AgentNoteView } from "./AgentMessages";
import { AuthoredMessage } from "./AuthoredMessage";
import { OutcomeRow } from "./rows";
import { ScreenLink } from "./ScreenLink";
import { PlainButton } from "@/components/PlainButton";

// Mensagens antigas não mudam de identidade (`createTranscript`): o `memo` poupa o Markdown delas.
export const UserMessage = memo(function UserMessage({ message, agentLink, taskId }: { message: UIMessage; agentLink?: AgentLink; taskId?: string }) {
  const { t } = useTranslation();
  const whole = message.parts.map((p) => (p.type === "text" ? p.content : "")).join("");
  const { text, results, screen } = useMemo(() => {
    const { text: sent, results } = splitCommandResults(whole);
    return { ...splitScreen(sent), results };
  }, [whole]);
  const attachments = metadataOf(message)?.attachments ?? [];
  const author = metadataOf(message)?.author;
  if (author) return <AuthoredMessage message={message} author={author} text={text} />;
  // Mensagem de outro agent gravada como se fosse do usuário: aparece como do agent que mandou.
  const notes = agentNotes(text);
  if (notes) {
    return (
      <div className="flex flex-col gap-2">
        {notes.map((note, i) => <AgentNoteView key={i} note={note} agentLink={agentLink} />)}
      </div>
    );
  }
  // A resposta a uma pergunta é do usuário; o fim de um pedido aprovado ou recusado foi o daemon que escreveu.
  const outcome = daemonNote(text);
  if (outcome && outcome.note !== "answer") return <OutcomeRow note={outcome.note} subject={outcome.text} text={text} />;
  // O que se vê, se copia e vai aos plugins é o que o usuário escreveu; a pergunta fica como citação.
  const own = outcome?.text ?? text;
  return (
    <div className="group flex flex-col items-end gap-1">
      {taskId && attachments.length > 0 && <UserAttachments taskId={taskId} attachments={attachments} />}
      {own && (
        <MessageMenu text={own}>
          <div className="av-user-bubble max-w-[85%] rounded-2xl rounded-br-md border border-[var(--av-border-subtle)] bg-[var(--av-surface,var(--ui-muted))] px-4 py-2.5 text-sm leading-relaxed whitespace-pre-wrap shadow-xs">
            {outcome?.question && <blockquote className="border-primary text-muted-fg mb-1.5 border-s-2 ps-2 text-xs wrap-anywhere">{outcome.question}</blockquote>}
            {own}
          </div>
        </MessageMenu>
      )}
      {screen && <ScreenLink screen={screen} />}
      {results.length > 0 && <SentCommands results={results} />}
      <div className="flex w-full flex-wrap items-center justify-end gap-2">
        {metadataOf(message)?.from && <span className="text-muted-fg text-xs">{t("transcript.fromParent")}</span>}
        {metadataOf(message)?.rewindTo != null && <RewindButton seq={metadataOf(message)!.rewindTo!} />}
        {own && <MessageButtons text={own} />}
        {/* Só as palavras do usuário: nem a mensagem de quem delegou, nem a opção que o agent escreveu. */}
        {taskId && own && !metadataOf(message)?.from && !isChosenOption(text) && <RememberThis taskId={taskId} text={own} />}
        <MessageTime message={message} />
      </div>
    </div>
  );
});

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
