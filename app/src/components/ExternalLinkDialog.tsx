// A confirmação antes de abrir um link do Markdown (o texto é do agent ou de quem escreveu o item). Fica no lugar da do
// Streamdown, que abre com `window.open`: no app desktop, isso cria uma janela do próprio app em vez de ir a um navegador.
import { useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { CheckIcon, CopyIcon, ExternalLinkIcon, GlobeIcon } from "lucide-react";
import type { LinkSafetyConfig, LinkSafetyModalProps } from "streamdown";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { openExternal, openInSystem, prefersInApp } from "@/lib/links";
import { markdownPortal } from "@/lib/markdown-portal";

function ExternalLinkDialog({ url, onClose }: Pick<LinkSafetyModalProps, "url" | "onClose">) {
  const { t } = useTranslation();
  // Fora do parágrafo do link: ali o HTML seria inválido e o diálogo herdaria o estilo do texto.
  const [container] = useState(markdownPortal);
  const [copied, setCopied] = useState(false);
  const inApp = prefersInApp(url);
  const open = (how: typeof openExternal) => {
    how(url).catch(fail);
    onClose();
  };
  const fail = (e: Error | string) =>
    void toast.error(t("workItems.openError"), { description: typeof e === "string" ? e : e.message });
  return createPortal(
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogBackdrop />
      <DialogContent data-link-confirm="" initialFocus='[data-slot="dialog-close"]'>
        <DialogTitle>{t("content.markdown.openExternalLink")}</DialogTitle>
        <DialogDescription>{t("content.markdown.externalLinkWarning")}</DialogDescription>
        <div className="border-line bg-muted flex items-start gap-1 rounded-md border py-1 ps-3 pe-1">
          <p className="max-h-40 min-w-0 flex-1 overflow-y-auto py-1.5 font-mono text-xs wrap-anywhere select-text">{url}</p>
          <Button data-variant="ghost" className="size-7 shrink-0 p-0" aria-label={t(copied ? "content.markdown.copied" : "content.markdown.copyLink")}
            title={t(copied ? "content.markdown.copied" : "content.markdown.copyLink")}
            onClick={() => void navigator.clipboard.writeText(url).then(() => setCopied(true))}>
            {copied ? <CheckIcon aria-hidden className="size-4" /> : <CopyIcon aria-hidden className="size-4" />}
          </Button>
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          <DialogClose className="me-auto">{t("content.markdown.close")}</DialogClose>
          {inApp && (
            <Button onClick={() => open(openInSystem)}>
              <ExternalLinkIcon aria-hidden className="size-4" />
              {t("content.markdown.openOutside")}
            </Button>
          )}
          <Button data-variant="solid" onClick={() => open(openExternal)}>
            {inApp ? <GlobeIcon aria-hidden className="size-4" /> : <ExternalLinkIcon aria-hidden className="size-4" />}
            {t(inApp ? "content.markdown.openInApp" : "content.markdown.openLink")}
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
