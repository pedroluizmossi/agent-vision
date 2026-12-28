// As imagens que uma ferramenta devolveu (ADR 0029): miniaturas que abrem num visualizador com zoom. O visualizador
// também abre as imagens que o usuário anexou (ADR 0030).
import { createContext, useCallback, useContext, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { ChevronLeftIcon, ChevronRightIcon, ImageOffIcon, ZoomInIcon, ZoomOutIcon } from "lucide-react";
import type { ToolImage } from "@/api";
import { attachmentLabel, useAttachment } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { ActionMenu, copyText } from "./menus/ActionMenu";
import { GifImage } from "./GifImage";

const ToolImageGalleryContext = createContext<((name: string) => boolean) | null>(null);

/**
 * Galeria compartilhada pelas imagens das ferramentas de uma conversa: abrir qualquer miniatura permite passar para
 * a próxima ou a anterior mesmo quando cada imagem veio de uma chamada diferente.
 */
export function ToolImageGallery({ taskId, names, children }: {
  taskId?: string;
  names: string[];
  children: ReactNode;
}) {
  const [open, setOpen] = useState<number | null>(null);
  const openByName = useCallback((name: string) => {
    const index = names.indexOf(name);
    if (index < 0) return false;
    setOpen(index);
    return true;
  }, [names]);
  return (
    <ToolImageGalleryContext.Provider value={taskId ? openByName : null}>
      {children}
      {taskId && <ImageViewer taskId={taskId} names={names} at={open} onMove={setOpen} />}
    </ToolImageGalleryContext.Provider>
  );
}

/**
 * As imagens de uma chamada de ferramenta, em miniatura. Cada uma abre o visualizador, que passa pelas outras e
 * alterna entre caber na tela e o tamanho real (com rolagem para andar pela imagem). Os arquivos vêm da pasta de
 * anexos da tarefa, com o token, como os anexos do usuário.
 */
export function ToolImages({ taskId, images, tool }: { taskId: string; images: ToolImage[]; tool?: string }) {
  const { t } = useTranslation();
  const openInGallery = useContext(ToolImageGalleryContext);
  const [open, setOpen] = useState<number | null>(null);
  if (images.length === 0) return null;
  const openAt = (i: number) => {
    if (openInGallery?.(images[i]!.name)) return;
    setOpen(i);
  };
  return (
    <>
      <ul aria-label={tool ? t("transcript.toolImages.label", { name: tool }) : t("transcript.toolImages.labelPlain")}
        className="flex flex-wrap items-start gap-2">
        {images.map((image, i) => (
          <li key={`${i}:${image.name}`}>
            <Thumbnail taskId={taskId} image={image}
              label={t("transcript.toolImages.open", { n: i + 1, count: images.length })} onOpen={() => openAt(i)} />
          </li>
        ))}
      </ul>
      {!openInGallery && <ImageViewer taskId={taskId} names={images.map((i) => i.name)} at={open} onMove={setOpen} />}
    </>
  );
}

/**
 * O visualizador de imagens da pasta de anexos da tarefa: aberto com `at`, passa pelas outras e alterna entre caber
 * na tela e o tamanho real. `onMove(null)` fecha.
 */
export function ImageViewer({ taskId, names, at, onMove }: {
  taskId: string;
  names: string[];
  at: number | null;
  onMove: (at: number | null) => void;
}) {
  return (
    <Dialog open={at !== null} onOpenChange={(next) => { if (!next) onMove(null); }}>
      <DialogBackdrop />
      {at !== null && names.length > 0 && (
        <Viewer taskId={taskId} names={names} at={Math.min(at, names.length - 1)} onMove={onMove} />
      )}
    </Dialog>
  );
}

function Thumbnail({ taskId, image, label, onOpen }: { taskId: string; image: ToolImage; label: string; onOpen: () => void }) {
  const { t } = useTranslation();
  const { url, failed, blob } = useAttachment(taskId, image.name);
  const [broken, setBroken] = useState(false);
  if (failed || broken) {
    return (
      <span className="border-line bg-muted text-muted-fg flex h-20 w-32 items-center justify-center gap-1.5 rounded-md border px-2 text-xs">
        <ImageOffIcon aria-hidden className="size-4 shrink-0" />
        {t("transcript.toolImages.error")}
      </span>
    );
  }
  if (!url) {
    return <span role="status" aria-label={t("transcript.toolImages.loading")} className="av-shimmer bg-muted block h-20 w-32 rounded-md" />;
  }
  return (
    <ActionMenu target={{ kind: "image", src: url, filename: attachmentLabel(image.name), open: onOpen, copy: copyText }}>
      <GifImage
        src={url}
        blob={blob}
        hint={image.name}
        alt=""
        decoding="async"
        onError={() => setBroken(true)}
        wrapperClassName="border-line hover:border-fg/30 inline-block overflow-hidden rounded-md border align-top transition-colors"
        className="block h-auto max-h-72 w-auto max-w-full object-contain"
        renderTrigger={(media) => (
          <button type="button" aria-label={label} title={label} onClick={onOpen} className="block cursor-zoom-in">
            {media}
          </button>
        )}
      />
    </ActionMenu>
  );
}

function Viewer({ taskId, names, at, onMove }: { taskId: string; names: string[]; at: number; onMove: (i: number) => void }) {
  const { t } = useTranslation();
  const [actual, setActual] = useState(false);
  const { url, failed } = useAttachment(taskId, names[at]!);
  // A imagem que o navegador não desenha (AVIF num WebKitGTK antigo) mostra o aviso, não o ícone quebrado.
  const [broken, setBroken] = useState<string | null>(null);
  const many = names.length > 1;
  const go = (step: number) => {
    setActual(false);
    onMove((at + step + names.length) % names.length);
  };
  // Só dentro do visualizador: as setas passam de imagem.
  const onKeyDown = (event: KeyboardEvent) => {
    if (!many || event.defaultPrevented) return;
    if (event.key === "ArrowLeft") { event.preventDefault(); go(-1); }
    if (event.key === "ArrowRight") { event.preventDefault(); go(1); }
  };
  const zoom = actual ? t("transcript.toolImages.fit") : t("transcript.toolImages.actual");
  return (
    <DialogContent className="modal-xl" onKeyDown={onKeyDown}>
      <DialogTitle className="text-sm font-medium">
        {many ? t("transcript.toolImages.title", { n: at + 1, count: names.length }) : t("transcript.toolImages.titleOne")}
      </DialogTitle>
      <div className={cx("bg-muted flex max-h-[75vh] min-h-40 rounded-md", actual ? "overflow-auto" : "items-center justify-center overflow-hidden")}>
        {failed || (url !== null && broken === url) ? (
          <p className="text-muted-fg m-auto flex items-center gap-2 text-sm">
            <ImageOffIcon aria-hidden className="size-4" />
            {t("transcript.toolImages.error")}
          </p>
        ) : url ? (
          // Ajustada, o botão encolhe com a janela: com a largura natural da imagem, o `max-w-full` dela não a limitaria.
          <button type="button" aria-label={zoom} title={zoom} onClick={() => setActual(!actual)}
            className={cx("block", actual ? "shrink-0 cursor-zoom-out" : "m-auto max-w-full min-w-0 cursor-zoom-in")}>
            <img src={url} alt={t("transcript.toolImages.title", { n: at + 1, count: names.length })} onError={() => setBroken(url)}
              className={cx("block", actual ? "max-w-none" : "max-h-[75vh] max-w-full object-contain")} />
          </button>
        ) : (
          <span role="status" aria-label={t("transcript.toolImages.loading")} className="av-shimmer m-auto block h-40 w-64 rounded-md" />
        )}
      </div>
      <div className="flex items-center justify-between gap-2">
        <div className="flex gap-1">
          {many && (
            <>
              <Button aria-label={t("transcript.toolImages.previous")} title={t("transcript.toolImages.previous")} onClick={() => go(-1)}>
                <ChevronLeftIcon aria-hidden className="size-4" />
              </Button>
              <Button aria-label={t("transcript.toolImages.next")} title={t("transcript.toolImages.next")} onClick={() => go(1)}>
                <ChevronRightIcon aria-hidden className="size-4" />
              </Button>
            </>
          )}
          <Button aria-label={zoom} title={zoom} onClick={() => setActual(!actual)} disabled={!url}>
            {actual ? <ZoomOutIcon aria-hidden className="size-4" /> : <ZoomInIcon aria-hidden className="size-4" />}
          </Button>
        </div>
        <DialogClose>{t("transcript.toolImages.close")}</DialogClose>
      </div>
    </DialogContent>
  );
}
