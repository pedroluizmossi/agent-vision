// O texto de um work item (descrição, comentários) em Markdown, com títulos em escala menor e as imagens sob controle.
import { createContext, useContext, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { Components } from "streamdown";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { toast } from "@ui-sdk/react/toast";
import { ExternalLinkIcon, ImageIcon, ImageOffIcon } from "lucide-react";
import { api, type IntegrationProvider } from "@/api";
import { useObjectUrl } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { Markdown } from "./Content";
import { GifImage } from "./GifImage";

/** O item de onde o texto veio: com ele, o daemon busca as imagens. */
export interface WorkItemImageSource {
  projectId: string;
  provider: IntegrationProvider;
  id: string;
}

const ImageSource = createContext<WorkItemImageSource | null>(null);

const heading = (Tag: "h4" | "h5" | "h6", className: string) => ({ children }: { children?: unknown; node?: unknown }) => (
  <Tag className={cx("mt-4 mb-1.5 font-semibold wrap-anywhere first:mt-0", className)}>{children as ReactNode}</Tag>
);
const minor = heading("h6", "text-muted-fg text-xs");

// Fora do componente: a identidade não muda, senão o Streamdown refaz tudo a cada render.
const components: Components = {
  // O título do item é um h3: os do texto ficam abaixo dele, em nível e em tamanho.
  h1: heading("h4", "text-sm"),
  h2: heading("h5", "text-sm"),
  h3: heading("h6", "text-xs"),
  h4: minor,
  h5: minor,
  h6: minor,
  ul: ({ children }) => <ul className="my-1.5 list-outside list-disc ps-5">{children}</ul>,
  ol: ({ children, start }) => <ol start={start} className="my-1.5 list-outside list-decimal ps-6">{children}</ol>,
  li: ({ children }) => <li className="my-0.5 wrap-anywhere [&>p]:my-0.5">{children}</li>,
  table: ({ children }) => (
    <div tabIndex={0} className="border-line my-2 max-w-full overflow-x-auto rounded-md border">
      <table className="w-full border-collapse text-sm">{children}</table>
    </div>
  ),
  img: ({ src, alt }) => <WorkItemImage src={typeof src === "string" ? src : ""} alt={alt ?? ""} />,
  // O `srcset` carregaria outra imagem por fora do daemon.
  picture: ({ children }) => <>{children}</>,
  source: () => null,
};

/**
 * Markdown de um work item. As imagens vêm sempre pelo daemon (anexo da fonte, com o login; de fora, sem credencial),
 * que só baixa as que estão no item. Sem `source` não dá para saber de que item são: fica o cartão com o link.
 */
export function WorkItemMarkdown({ text, source = null, className }: {
  text: string;
  source?: WorkItemImageSource | null;
  className?: string;
}) {
  return (
    <ImageSource value={source}>
      <Markdown text={text} components={components} className={cx("min-w-0 wrap-anywhere", className)} />
    </ImageSource>
  );
}

function WorkItemImage({ src, alt }: { src: string; alt: string }) {
  const source = useContext(ImageSource);
  const url = externalHttpsUrl(src);
  if (!url) return alt ? <span className="text-muted-fg">{alt}</span> : null;
  return source
    ? <AttachedImage source={source} url={url.href} alt={alt} />
    : <ImageCard url={url.href} alt={alt} note={url.host} />;
}

function AttachedImage({ source, url, alt }: { source: WorkItemImageSource; url: string; alt: string }) {
  const { t } = useTranslation();
  const image = useQuery({
    queryKey: ["work-item-image", source.projectId, source.provider, source.id, url],
    queryFn: () => api.workItemImage(source.projectId, source.provider, source.id, url),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 60_000,
    retry: false,
  });
  const src = useObjectUrl(image.data);
  if (image.isError) return <ImageCard url={url} alt={alt} note={image.error.message} failed />;
  if (!src) return <span role="status" className="av-shimmer text-muted-fg block text-xs">{t("workItems.image.loading")}</span>;
  return <LoadedImage src={src} blob={image.data} url={url} alt={alt} />;
}

export function LoadedImage({ src, blob, url, path, alt }: { src: string; blob?: Blob | null; url?: string; path?: string; alt: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [failed, setFailed] = useState(false);
  if (failed) return <ImageCard url={url} alt={alt} note={t("workItems.image.error")} failed />;
  const label = t("workItems.image.enlarge", { alt: alt || t("workItems.image.alt") });
  const filename = (path?.split(/[\\/]/).pop() || url?.split("/").pop()?.split(/[?#]/)[0] || alt || "imagem.png").trim();
  const target = { kind: "image" as const, src, filename, path, url, open: () => setOpen(true), copy: copyText };
  return (
    <>
      <ActionMenu target={target} inline>
        <GifImage
          src={src}
          blob={blob}
          hint={path ?? url}
          alt={alt}
          referrerPolicy="no-referrer"
          decoding="async"
          onError={() => setFailed(true)}
          wrapperClassName="border-line my-1 inline-block max-w-full overflow-hidden rounded-md border align-top"
          className="block h-auto max-w-full"
          renderTrigger={(media) => (
            <button type="button" aria-label={label} title={label} onClick={() => setOpen(true)}
              className="block max-w-full cursor-zoom-in">
              {media}
            </button>
          )}
        />
      </ActionMenu>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogBackdrop />
        <DialogContent className="modal-xl">
          <DialogTitle className="text-sm font-medium wrap-anywhere">{alt || t("workItems.image.alt")}</DialogTitle>
          <ActionMenu target={target}>
            <img src={src} alt={alt} referrerPolicy="no-referrer" className="mx-auto block h-auto max-w-full" />
          </ActionMenu>
          <div className="flex justify-end gap-2">
            {url && <OpenInBrowser url={url} />}
            <DialogClose>{t("workItems.image.close")}</DialogClose>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}

// Só `span`: a imagem pode estar no meio de um parágrafo.
export function ImageCard({ url, alt, note, failed = false }: {
  url?: string;
  alt: string;
  note: string;
  failed?: boolean;
}) {
  const { t } = useTranslation();
  const Icon = failed ? ImageOffIcon : ImageIcon;
  return (
    <span role="group" aria-label={alt || t("workItems.image.alt")}
      className="border-line my-1 flex max-w-full flex-wrap items-center gap-x-2 gap-y-1 rounded-md border px-2 py-1.5 text-xs">
      <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
      <span className="min-w-0 flex-1 basis-32">
        {alt && <span className="block truncate">{alt}</span>}
        <span className="text-muted-fg block wrap-anywhere">{note}</span>
      </span>
      <span className="flex flex-wrap gap-1">
        {url && <OpenInBrowser url={url} />}
      </span>
    </span>
  );
}

function OpenInBrowser({ url }: { url: string }) {
  const { t } = useTranslation();
  return (
    <Button className="h-auto px-2 py-0.5 text-xs"
      onClick={() => openExternal(url).catch((e: Error) => toast.error(t("workItems.openError"), { description: e.message }))}>
      <ExternalLinkIcon aria-hidden className="size-3.5" /> <span>{t("workItems.openInBrowser")}</span>
    </Button>
  );
}
