// A confirmação antes de abrir um link do Markdown (o texto é do agent ou de quem escreveu o item). Fica no lugar da do
// Streamdown, que abre com `window.open`: no app desktop, isso cria uma janela do próprio app em vez de ir a um navegador.
import { useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { CheckIcon, CopyIcon, ExternalLinkIcon } from "lucide-react";
import type { LinkSafetyConfig, LinkSafetyModalProps } from "streamdown";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { openExternal } from "@/lib/links";
import { markdownPortal } from "@/lib/markdown-portal";

function ExternalLinkDialog({ url, onClose }: Pick<LinkSafetyModalProps, "url" | "onClose">) {
  const { t } = useTranslation();
  // Fora do parágrafo do link: ali o HTML seria inválido e o diálogo herdaria o estilo do texto.
  const [container] = useState(markdownPortal);
  const [copied, setCopied] = useState(false);
  const fail = (e: Error | string) =>
    void toast.error(t("workItems.openError"), { description: typeof e === "string" ? e : e.message });
  return createPortal(
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogBackdrop />
      <DialogContent data-link-confirm="">
        <DialogTitle>{t("content.markdown.openExternalLink")}</DialogTitle>
        <DialogDescription>{t("content.markdown.externalLinkWarning")}</DialogDescription>
        <p className="border-line bg-muted max-h-40 overflow-y-auto rounded-md border px-3 py-2 font-mono text-xs wrap-anywhere select-text">{url}</p>
        <div className="flex flex-wrap justify-end gap-2">
          <DialogClose className="me-auto">{t("content.markdown.close")}</DialogClose>
          <Button onClick={() => void navigator.clipboard.writeText(url).then(() => setCopied(true))}>
            {copied ? <CheckIcon aria-hidden className="size-4" /> : <CopyIcon aria-hidden className="size-4" />}
            {t(copied ? "content.markdown.copied" : "content.markdown.copyLink")}
          </Button>
          <Button data-variant="solid" onClick={() => {
            openExternal(url).catch(fail);
            onClose();
          }}>
            <ExternalLinkIcon aria-hidden className="size-4" />
            {t("content.markdown.openLink")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>,
    container,
  );
}

/** Fora do componente: a identidade não muda, senão o Streamdown refaz tudo a cada render. */
export const linkSafety: LinkSafetyConfig = {
  enabled: true,
  renderModal: ({ isOpen, url, onClose }) => (isOpen ? <ExternalLinkDialog url={url} onClose={onClose} /> : null),
};
