// Imagem que pausa GIFs animados depois de algumas voltas: desmonta o `<img>` e mostra o quadro congelado num `<canvas>`,
// encerrando a decodificação e a repintura contínua (no app desktop CEF/XWayland, GIFs grandes derrubam o FPS do monitor).
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { PauseIcon, PlayIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { gifPlayDurationMs, isGifBlob, parseGif, type GifInfo } from "@/lib/gif";
import { PlainButton } from "@/components/PlainButton";

function prefersReducedMotion(): boolean {
  return typeof window !== "undefined" && !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
}

export interface GifImageProps {
  src: string;
  blob?: Blob | null;
  /** Caminho ou URL, usado como pista quando o `blob` ainda não tem MIME. */
  hint?: string;
  alt: string;
  className?: string;
  referrerPolicy?: "no-referrer";
  decoding?: "async" | "sync" | "auto";
  onError?: () => void;
  /** Envolve a imagem clicável (ex.: botão de ampliar) sem aninhar o botão de play/pause dentro dele. */
  renderTrigger: (media: ReactNode) => ReactNode;
  wrapperClassName?: string;
  /** Versão compacta do selo (miniaturas pequenas). */
  compact?: boolean;
}

export function GifImage({
  src,
  blob,
  hint,
  alt,
  className,
  referrerPolicy,
  decoding = "async",
  onError,
  renderTrigger,
  wrapperClassName,
  compact = false,
}: GifImageProps) {
  const { t } = useTranslation();
  const maybeGif = isGifBlob(blob, hint);
  const [info, setInfo] = useState<GifInfo | null>(null);
  const [playing, setPlaying] = useState(() => !prefersReducedMotion());
  const [captured, setCaptured] = useState(false);
  const [inView, setInView] = useState(true);
  const [pageVisible, setPageVisible] = useState(() => typeof document === "undefined" || document.visibilityState !== "hidden");
  const containerRef = useRef<HTMLSpanElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  // Lê os metadados do GIF para saber se tem mais de um quadro e quanto dura cada volta.
  useEffect(() => {
    if (!maybeGif || !blob) {
      setInfo(null);
      return;
    }
    let cancelled = false;
    blob.arrayBuffer().then(
      (buf) => {
        if (!cancelled) setInfo(parseGif(new Uint8Array(buf)));
      },
      () => {
        if (!cancelled) setInfo(null);
      },
    );
    return () => { cancelled = true; };
  }, [maybeGif, blob]);

  // Ao trocar a imagem, volta ao estado inicial.
  useEffect(() => {
    setCaptured(false);
    setPlaying(!prefersReducedMotion());
  }, [src]);

  const animated = maybeGif && (info ? info.animated : !blob);

  const captureFrame = useCallback((): boolean => {
    const img = imgRef.current;
    const canvas = canvasRef.current;
    if (!img || !canvas || !img.complete || img.naturalWidth === 0 || img.naturalHeight === 0) return false;
    if (canvas.width !== img.naturalWidth) canvas.width = img.naturalWidth;
    if (canvas.height !== img.naturalHeight) canvas.height = img.naturalHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx) return false;
    try {
      ctx.drawImage(img, 0, 0);
      return true;
    } catch {
      return false;
    }
  }, []);

  // Observa visibilidade na tela: fora do viewport o GIF não consome nem gasta as voltas iniciais.
  useEffect(() => {
    if (!animated) return;
    const el = containerRef.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      const visible = entries.at(-1)?.isIntersecting ?? true;
      if (!visible) captureFrame();
      setInView(visible);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [animated, captureFrame]);

  // Pausa quando a janela ou aba fica oculta.
  useEffect(() => {
    if (!animated || typeof document === "undefined") return;
    const onVisibility = () => {
      const visible = document.visibilityState !== "hidden";
      if (!visible) captureFrame();
      setPageVisible(visible);
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, [animated, captureFrame]);

  // Se a imagem já estava em cache quando `animated` ficou verdadeiro, `onLoad` pode não disparar de novo.
  useEffect(() => {
    if (!animated || captured) return;
    if (captureFrame()) {
      setCaptured(true);
      if (prefersReducedMotion()) setPlaying(false);
    }
  }, [animated, captured, captureFrame]);

  // Conta o tempo de reprodução só enquanto está visível e tocando; ao terminar, congela no quadro atual.
  useEffect(() => {
    if (!animated || !playing || !captured || !inView || !pageVisible) return;
    const duration = gifPlayDurationMs(info);
    const timer = window.setTimeout(() => {
      captureFrame();
      setPlaying(false);
    }, duration);
    return () => window.clearTimeout(timer);
  }, [animated, playing, captured, inView, pageVisible, info, captureFrame]);

  if (!animated) {
    return (
      <span ref={containerRef} className={wrapperClassName}>
        {renderTrigger(
          <img src={src} alt={alt} referrerPolicy={referrerPolicy} decoding={decoding} onError={onError} className={className} />,
        )}
      </span>
    );
  }

  // Só desmonta o `<img>` depois de capturar pelo menos um quadro no `<canvas>`.
  const active = playing && inView && pageVisible;
  const showCanvas = captured && !active;

  const handleLoad = () => {
    if (captureFrame()) setCaptured(true);
    if (prefersReducedMotion()) setPlaying(false);
  };

  const toggle = () => {
    if (playing) {
      captureFrame();
      setPlaying(false);
    } else {
      setPlaying(true);
    }
  };

  const label = t(playing ? "workItems.image.gifPause" : "workItems.image.gifPlay");

  return (
    <span ref={containerRef} className={cx("group/gif relative", wrapperClassName)}>
      {renderTrigger(
        <>
          <canvas
            ref={canvasRef}
            role="img"
            aria-label={alt || undefined}
            aria-hidden={!showCanvas || undefined}
            className={cx(className, !showCanvas && "hidden")}
          />
          {!showCanvas && (
            <img
              ref={imgRef}
              src={src}
              alt={alt}
              referrerPolicy={referrerPolicy}
              decoding={decoding}
              onLoad={handleLoad}
              onError={onError}
              className={className}
            />
          )}
        </>,
      )}
      <PlainButton
        aria-label={label}
        aria-pressed={playing}
        title={label}
        onClick={(e) => {
          e.stopPropagation();
          toggle();
        }}
        className={cx(
          "absolute bottom-1.5 left-1.5 z-10 inline-flex items-center gap-1 rounded-pill bg-black/75 font-mono text-[10px] leading-none font-semibold text-white shadow-sm transition-opacity hover:bg-black/90 focus-visible:opacity-100",
          compact ? "px-1.5 py-1" : "px-2 py-1",
          playing ? "opacity-60 group-hover/gif:opacity-100" : "opacity-95",
        )}
      >
        {playing
          ? <PauseIcon aria-hidden className="size-2.5 shrink-0" />
          : <PlayIcon aria-hidden className="size-2.5 shrink-0 fill-current" />}
        <span>GIF</span>
      </PlainButton>
    </span>
  );
}
