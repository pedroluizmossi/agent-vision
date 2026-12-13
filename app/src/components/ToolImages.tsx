// As imagens que uma ferramenta devolveu (ADR 0029): miniaturas que abrem num visualizador com zoom. O visualizador
// também abre as imagens que o usuário anexou (ADR 0030).
import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { ChevronLeftIcon, ChevronRightIcon, ImageOffIcon, ZoomInIcon, ZoomOutIcon } from "lucide-react";
import type { ToolImage } from "@/api";
import { useAttachment } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const openAction = defineControl("toolImages.open", "contextMenu.actions");
const titleAction = defineControl("toolImages.title", "transcript.toolImages.title");
const previousAction = defineControl("toolImages.previous", "transcript.toolImages.previous");
const nextAction = defineControl("toolImages.next", "transcript.toolImages.next");
const zoomAction = defineControl("toolImages.zoom", "contextMenu.actions");


/**
 * As imagens de uma chamada de ferramenta, em miniatura. Cada uma abre o visualizador, que passa pelas outras e
 * alterna entre caber na tela e o tamanho real (com rolagem para andar pela imagem). Os arquivos vêm da pasta de
 * anexos da tarefa, com o token, como os anexos do usuário.
 */
export function ToolImages({ taskId, images, tool }: { taskId: string; images: ToolImage[]; tool?: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<number | null>(null);
  if (images.length === 0) return null;
  return (
    <>
      <ul aria-label={tool ? t("transcript.toolImages.label", { name: tool }) : t("transcript.toolImages.labelPlain")}
        className="flex flex-wrap items-start gap-2">
        {images.map((image, i) => (
          <li key={`${i}:${image.name}`}>
            <Thumbnail taskId={taskId} image={image}
              label={t("transcript.toolImages.open", { n: i + 1, count: images.length })} onOpen={() => setOpen(i)} />
          </li>
        ))}
      </ul>
      <ImageViewer taskId={taskId} names={images.map((i) => i.name)} at={open} onMove={setOpen} />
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
  const { url, failed } = useAttachment(taskId, image.name);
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
    <button type="button" aria-label={label} title={label} {...openAction.button(onOpen)}
      className="border-line hover:border-fg/30 block cursor-zoom-in overflow-hidden rounded-md border transition-colors">
      <img src={url} alt="" decoding="async" onError={() => setBroken(true)} className="block h-auto max-h-72 w-auto max-w-full object-contain" />
    </button>
  );
}

function Viewer({ taskId, names, at, onMove }: { taskId: string; names: string[]; at: number; onMove: (i: number) => void }) {
  const { t } = useTranslation();
  const [actual, setActual] = useState(false);
  const { url, failed } = useAttachment(taskId, names[at]!);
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
        {failed ? (
          <p className="text-muted-fg m-auto flex items-center gap-2 text-sm">
            <ImageOffIcon aria-hidden className="size-4" />
            {t("transcript.toolImages.error")}
          </p>
        ) : url ? (
          <button type="button" aria-label={zoom} title={zoom} {...titleAction.button(() => setActual(!actual))}
            className={cx("block shrink-0", actual ? "cursor-zoom-out" : "m-auto cursor-zoom-in")}>
            <img src={url} alt={t("transcript.toolImages.title", { n: at + 1, count: names.length })}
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
              <Button aria-label={t("transcript.toolImages.previous")} title={t("transcript.toolImages.previous")} {...previousAction.button(() => go(-1))}>
                <ChevronLeftIcon aria-hidden className="size-4" />
              </Button>
              <Button aria-label={t("transcript.toolImages.next")} title={t("transcript.toolImages.next")} {...nextAction.button(() => go(1))}>
                <ChevronRightIcon aria-hidden className="size-4" />
              </Button>
            </>
          )}
          <Button aria-label={zoom} title={zoom} {...zoomAction.button(() => setActual(!actual), { disabled: !url })}>
            {actual ? <ZoomOutIcon aria-hidden className="size-4" /> : <ZoomInIcon aria-hidden className="size-4" />}
          </Button>
        </div>
        <DialogClose>{t("transcript.toolImages.close")}</DialogClose>
      </div>
    </DialogContent>
  );
}
