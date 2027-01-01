// O visualizador de imagens do app, um só para todas: as das ferramentas (ADR 0029), as que o usuário anexou (ADR 0030), as das
// respostas e as dos work items. Ocupa a janela inteira e passa pelas outras imagens da mesma galeria.
import { createContext, useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { ChevronLeftIcon, ChevronRightIcon, CopyIcon, DownloadIcon, ExternalLinkIcon, ImageOffIcon, MinusIcon, PlusIcon, XIcon } from "lucide-react";
import { attachmentLabel, useAttachment, useObjectUrl } from "@/lib/attachments";
import { cx } from "@/lib/cx";
import { copyImageFromUrl, saveFromUrl } from "@/lib/image-actions";
import { openExternal } from "@/lib/links";
import { ActionMenu, copyText } from "./menus/ActionMenu";

/** Uma imagem que o visualizador mostra: um anexo da tarefa, buscado no daemon quando ela aparece, ou o conteúdo já em mãos. */
export interface ViewerImage {
  /** Única na galeria. A miniatura a leva em `data-viewer-key`, que diz o lugar dela na sequência. */
  key: string;
  /** O nome que o usuário reconhece, se há um. */
  name?: string;
  attachment?: { taskId: string; name: string };
  blob?: Blob | null;
  /** O endereço de onde ela veio, para abrir no navegador. */
  url?: string;
  path?: string;
}

export const attachmentImage = (taskId: string, name: string, label?: string): ViewerImage => ({
  key: `anexo:${name}`, name: label, attachment: { taskId, name },
});

interface Gallery {
  open: (image: ViewerImage) => void;
  /** Põe na galeria uma imagem que só se conhece quando ela está na tela. Devolve como tirá-la. */
  add: (image: ViewerImage) => () => void;
}
const GalleryContext = createContext<Gallery | null>(null);

/**
 * Junta as imagens que estão na tela às conhecidas de antemão: cada uma entra depois da que a antecede na página. As conhecidas podem
 * não estar na tela (uma conversa longa só desenha o fim), então a ordem delas é a da lista.
 */
export function inOrder(known: ViewerImage[], added: ReadonlyMap<string, ViewerImage>, onScreen: string[]): ViewerImage[] {
  const out = [...new Map(known.map((image) => [image.key, image])).values()];
  let last = -1;
  const waiting: ViewerImage[] = [];
  const has = new Set(out.map((image) => image.key));
  for (const key of onScreen) {
    const at = out.findIndex((image) => image.key === key);
    if (at >= 0) {
      // As que vieram antes da primeira conhecida ficam logo antes dela.
      out.splice(at, 0, ...waiting);
      last = at + waiting.length;
      waiting.length = 0;
      continue;
    }
    const image = added.get(key);
    if (!image || has.has(key)) continue;
    has.add(key);
    if (last < 0) waiting.push(image);
    else out.splice(++last, 0, image);
  }
  return [...out, ...waiting];
}

/** As imagens que abrem juntas no visualizador. `images`: as que já se conhece sem estarem na tela, na ordem da página. */
export function ImageGallery({ images = [], children }: { images?: ViewerImage[]; children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const added = useRef(new Map<string, ViewerImage>());
  const known = useRef(images);
  known.current = images;
  const [open, setOpen] = useState<{ images: ViewerImage[]; at: number } | null>(null);
  const gallery = useMemo<Gallery>(() => ({
    open: (image) => {
      const onScreen = [...root.current?.querySelectorAll<HTMLElement>("[data-viewer-key]") ?? []].map((el) => el.dataset.viewerKey!);
      const all = inOrder(known.current, added.current, onScreen);
      const at = all.findIndex((other) => other.key === image.key);
      setOpen(at < 0 ? { images: [image], at: 0 } : { images: all, at });
    },
    add: (image) => {
      added.current.set(image.key, image);
      return () => { if (added.current.get(image.key) === image) added.current.delete(image.key); };
    },
  }), []);
  const move = useCallback((at: number | null) => setOpen((now) => (now && at !== null ? { ...now, at } : null)), []);
  return (
    <GalleryContext value={gallery}>
      <div ref={root} className="contents">{children}</div>
      <ImageViewer images={open?.images ?? []} at={open?.at ?? null} onMove={move} />
    </GalleryContext>
  );
}

/**
 * O que a miniatura de uma imagem precisa: `open` e a `viewerKey` do elemento dela. Fora de uma galeria, ela abre sozinha no `viewer`,
 * que quem chama desenha.
 */
export function useViewerImage(image: Omit<ViewerImage, "key">) {
  const gallery = useContext(GalleryContext);
  const key = `imagem:${useId()}`;
  const [alone, setAlone] = useState(false);
  const { name, blob, url, path } = image;
  const own = useMemo<ViewerImage>(() => ({ key, name, blob, url, path }), [key, name, blob, url, path]);
  useEffect(() => gallery?.add(own), [gallery, own]);
  return {
    viewerKey: key,
    open: () => (gallery ? gallery.open(own) : setAlone(true)),
    viewer: gallery ? null : <ImageViewer images={[own]} at={alone ? 0 : null} onMove={(at) => setAlone(at !== null)} />,
  };
}

/** Abre na galeria em volta uma imagem que ela já conhece (`images`). */
export const useGallery = () => useContext(GalleryContext);

/** Aberto com `at`, passa pelas outras imagens. `onMove(null)` fecha. */
export function ImageViewer({ images, at, onMove }: { images: ViewerImage[]; at: number | null; onMove: (at: number | null) => void }) {
  return (
    <Dialog open={at !== null && images.length > 0} onOpenChange={(next) => { if (!next) onMove(null); }}>
      <DialogBackdrop className="av-viewer-backdrop" />
      {at !== null && images.length > 0 && <Viewer images={images} at={Math.min(at, images.length - 1)} onMove={onMove} />}
    </Dialog>
  );
}

const MAX_SCALE = 8;
/** Quanto cada passo do teclado e dos botões muda o zoom. */
const STEP = 1.4;
/** O ponteiro que andou mais que isto arrastou a imagem, e não clicou nela. */
const DRAG_PX = 4;

interface Size { width: number; height: number }
/** O zoom sobre o tamanho natural, e o quanto a imagem saiu do centro. `null`: cabe na tela. */
type View = { scale: number; x: number; y: number } | null;

const limit = (value: number, max: number) => Math.min(Math.max(value, -max), max);

/** O zoom novo, com o ponto da imagem sob `point` (a partir do centro da tela) parado no lugar. */
export function zoomAt(view: View, fit: number, scale: number, natural: Size, stage: Size, point = { x: 0, y: 0 }): View {
  // Uma imagem menor que a tela já aparece no tamanho real: abaixo do que cabe, não há o que ver.
  const next = Math.min(Math.max(scale, fit), Math.max(MAX_SCALE, fit));
  if (next <= fit * 1.001) return null;
  const now = view ?? { scale: fit, x: 0, y: 0 };
  const ratio = next / now.scale;
  return pan({ scale: next, x: point.x - (point.x - now.x) * ratio, y: point.y - (point.y - now.y) * ratio }, natural, stage);
}

/** Mantém a imagem na tela: ela anda só até a borda, e fica no centro no lado em que cabe. */
function pan(view: NonNullable<View>, natural: Size, stage: Size): View {
  return {
    scale: view.scale,
    x: limit(view.x, Math.max(0, (natural.width * view.scale - stage.width) / 2)),
    y: limit(view.y, Math.max(0, (natural.height * view.scale - stage.height) / 2)),
  };
}

const TOOL = "av-viewer-button";
/** A imagem sem nome é salva com a extensão do que ela é. */
const EXTENSIONS: Record<string, string> = { "image/jpeg": "jpg", "image/webp": "webp", "image/gif": "gif", "image/svg+xml": "svg", "image/avif": "avif" };

export const unnamedImage = (name: string, blob?: Blob | null) => `${name}.${EXTENSIONS[blob?.type ?? ""] ?? "png"}`;

function Viewer({ images, at, onMove }: { images: ViewerImage[]; at: number; onMove: (at: number | null) => void }) {
  const { t } = useTranslation();
  const image = images[at]!;
  const many = images.length > 1;
  const attached = useAttachment(image.attachment?.taskId ?? "", image.attachment?.name ?? "", !!image.attachment);
  const own = useObjectUrl(image.blob);
  const src = image.attachment ? attached.url : own;
  const [natural, setNatural] = useState<(Size & { src: string }) | null>(null);
  // A imagem que o navegador não desenha mostra o aviso, não o ícone quebrado.
  const [broken, setBroken] = useState<string | null>(null);
  const [view, setView] = useState<View>(null);
  const [stage, setStage] = useState<Size>({ width: 0, height: 0 });
  const stageRef = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number; from: NonNullable<View> | null; moved: boolean } | null>(null);
  const failed = attached.failed || (src !== null && broken === src);
  const size = natural?.src === src ? natural : null;
  const fit = size && stage.width ? Math.min(1, stage.width / size.width, stage.height / size.height) : 1;
  const scale = view?.scale ?? fit;
  const count = t("transcript.toolImages.title", { n: at + 1, count: images.length });
  const filename = image.name ?? (image.attachment ? attachmentLabel(image.attachment.name) : unnamedImage(t("image.defaultName"), image.blob));

  useLayoutEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const measure = () => setStage({ width: el.clientWidth, height: el.clientHeight });
    measure();
    if (typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const go = (step: number) => {
    setView(null);
    onMove((at + step + images.length) % images.length);
  };
  const zoom = useCallback((change: (scale: number) => number, point?: { x: number; y: number }) => {
    if (size) setView((now) => zoomAt(now, fit, change(now?.scale ?? fit), size, stage, point));
  }, [fit, size, stage]);
  // Caber na tela e o tamanho real. A imagem que já aparece no tamanho real vai ao dobro.
  const toggle = (point?: { x: number; y: number }) => zoom(() => (view ? fit : fit < 1 ? 1 : 2), point);
  const fromCenter = (event: { clientX: number; clientY: number }) => {
    const box = stageRef.current!.getBoundingClientRect();
    return { x: event.clientX - box.left - box.width / 2, y: event.clientY - box.top - box.height / 2 };
  };

  // O ouvinte de `wheel` do React é passivo: não daria para impedir o zoom da página com Ctrl.
  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      // Um dente da roda manda uns 100 px; o touchpad manda muitos pedaços pequenos.
      const pixels = event.deltaY * (event.deltaMode === 1 ? 16 : 1);
      zoom((now) => now * Math.exp(-limit(pixels, 120) * (event.ctrlKey ? 0.01 : 0.002)), fromCenter(event));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoom]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    const run = {
      ArrowLeft: many ? () => go(-1) : undefined,
      ArrowRight: many ? () => go(1) : undefined,
      "+": () => zoom((now) => now * STEP), "=": () => zoom((now) => now * STEP),
      "-": () => zoom((now) => now / STEP), "0": () => setView(null),
    }[event.key];
    if (!run) return;
    event.preventDefault();
    run();
  };
  const onPointerDown = (event: PointerEvent) => {
    if (event.button !== 0) return;
    drag.current = { x: event.clientX, y: event.clientY, from: view, moved: false };
    if (view) stageRef.current?.setPointerCapture?.(event.pointerId);
  };
  const onPointerMove = (event: PointerEvent) => {
    const start = drag.current;
    if (!start) return;
    const [dx, dy] = [event.clientX - start.x, event.clientY - start.y];
    if (Math.hypot(dx, dy) > DRAG_PX) start.moved = true;
    if (start.moved && start.from && size) setView(pan({ ...start.from, x: start.from.x + dx, y: start.from.y + dy }, size, stage));
  };
  // O clique fora da imagem fecha; nela, alterna o zoom no ponto clicado.
  const onPointerUp = (event: PointerEvent) => {
    const start = drag.current;
    drag.current = null;
    if (!start || start.moved) return;
    const box = stageRef.current?.querySelector("img")?.getBoundingClientRect();
    const inside = box && event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    if (inside) toggle(fromCenter(event));
    else if (!failed && !src) return;
    else onMove(null);
  };
  const button = (label: string, icon: ReactNode, onClick: () => void, disabled = false) => (
    <Button className={TOOL} aria-label={label} title={label} onClick={onClick} disabled={disabled}>{icon}</Button>
  );
  const icon = "size-4";
  const zoomLabel = t(view ? "transcript.toolImages.fit" : fit < 1 ? "transcript.toolImages.actual" : "image.enlarge");
  const target = { kind: "image" as const, src: src ?? "", filename, path: image.path, url: image.url, open: () => toggle(), copy: copyText };

  return (
    <DialogContent className="av-viewer" onKeyDown={onKeyDown}>
      <DialogTitle className="sr-only">{many ? count : image.name ?? t("transcript.toolImages.titleOne")}</DialogTitle>
      <div className="flex min-h-12 items-center gap-1 px-3">
        <p className="min-w-0 flex-1 truncate text-sm" title={image.path ?? image.name}>{image.name}</p>
        {button(t("image.copy"), <CopyIcon aria-hidden className={icon} />, () => void copyImageFromUrl(src!), !src || failed)}
        {button(t("image.save"), <DownloadIcon aria-hidden className={icon} />, () => saveFromUrl(src!, filename), !src || failed)}
        {image.url && button(t("workItems.openInBrowser"), <ExternalLinkIcon aria-hidden className={icon} />, () => void openExternal(image.url!))}
        {button(t("transcript.toolImages.close"), <XIcon aria-hidden className={icon} />, () => onMove(null))}
      </div>
      <div ref={stageRef} onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={() => { drag.current = null; }}
        className="relative flex min-h-0 flex-1 touch-none items-center justify-center overflow-hidden select-none">
        {failed ? (
          <p className="flex items-center gap-2 text-sm"><ImageOffIcon aria-hidden className={icon} />{t("transcript.toolImages.error")}</p>
        ) : src ? (
          <ActionMenu target={target}>
            <img src={src} alt={image.name ?? count} draggable={false} referrerPolicy="no-referrer" onError={() => setBroken(src)}
              onLoad={(event) => {
                const { naturalWidth: width, naturalHeight: height } = event.currentTarget;
                // Um SVG sem medida própria fica só com o que o navegador der, sem zoom.
                if (width && height) setNatural({ src, width, height });
              }}
              style={size ? { width: size.width * scale, height: size.height * scale, translate: `${view?.x ?? 0}px ${view?.y ?? 0}px` } : undefined}
              className={cx("block shrink-0", size ? "max-w-none" : "max-h-full max-w-full object-contain", view ? "cursor-grab active:cursor-grabbing" : "cursor-zoom-in")} />
          </ActionMenu>
        ) : (
          <span role="status" aria-label={t("transcript.toolImages.loading")} className="av-shimmer block h-40 w-64 rounded-md" />
        )}
      </div>
      <div className="flex min-h-14 flex-wrap items-center justify-center gap-x-6 gap-y-1 px-3">
        {many && (
          <div className="flex items-center gap-1">
            {button(t("transcript.toolImages.previous"), <ChevronLeftIcon aria-hidden className={icon} />, () => go(-1))}
            <span aria-hidden className="min-w-16 text-center text-sm tabular-nums">{t("image.position", { n: at + 1, count: images.length })}</span>
            {button(t("transcript.toolImages.next"), <ChevronRightIcon aria-hidden className={icon} />, () => go(1))}
          </div>
        )}
        <div className="flex items-center gap-1">
          {button(t("image.zoomOut"), <MinusIcon aria-hidden className={icon} />, () => zoom((now) => now / STEP), !view)}
          <Button className={cx(TOOL, "w-16 px-0 text-sm tabular-nums")} title={zoomLabel} aria-label={zoomLabel} onClick={() => toggle()} disabled={!size}>
            {Math.round(scale * 100)}%
          </Button>
          {button(t("image.zoomIn"), <PlusIcon aria-hidden className={icon} />, () => zoom((now) => now * STEP), !size || scale >= MAX_SCALE)}
        </div>
      </div>
    </DialogContent>
  );
}
