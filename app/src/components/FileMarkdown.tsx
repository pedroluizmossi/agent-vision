// Um arquivo Markdown do projeto ou da tarefa como página. Links e imagens relativos partem da pasta do arquivo: o link
// abre o outro arquivo no editor e a imagem vem pelo daemon, com as mesmas regras de leitura.
import { createContext, useContext, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ChevronRightIcon, InfoIcon, LightbulbIcon, MessageSquareWarningIcon, OctagonAlertIcon, QuoteIcon, TriangleAlertIcon, type LucideIcon,
} from "lucide-react";
import type { Components } from "streamdown";
import { api } from "@/api";
import { useObjectUrl } from "@/lib/attachments";
import { toast } from "@ui-sdk/react/toast";
import { cx } from "@/lib/cx";
import { externalHttpsUrl } from "@/lib/links";
import { anchorIndex, anchorOf, callouts, markdownPage, relativeFiles, type Callout as CalloutKind } from "@/lib/markdown-file";
import { Markdown } from "./Content";
import { PlainButton } from "./PlainButton";
import type { FileScope } from "./TaskFiles";
import { ImageGallery, useGallery } from "./ImageViewer";
import { ImageCard, LoadedImage } from "./WorkItemMarkdown";

interface Page {
  scope: FileScope;
  open: (path: string, line?: number) => void;
  jump: (anchor: string) => void;
}
const PageContext = createContext<Page | null>(null);

const textOf = (node: ReactNode): string => {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (node && typeof node === "object" && "props" in node) return textOf((node.props as { children?: ReactNode }).children);
  return "";
};

const heading = (Tag: "h1" | "h2" | "h3" | "h4" | "h5" | "h6", className: string) => ({ children }: { children?: unknown; node?: unknown }) => (
  <Tag data-anchor={anchorOf(textOf(children as ReactNode))} className={cx("mt-6 mb-2 font-semibold wrap-anywhere first:mt-0", className)}>{children as ReactNode}</Tag>
);

// Fora do componente: a identidade não muda, senão o Streamdown refaz tudo a cada render.
const components: Components = {
  h1: heading("h1", "border-line border-b pb-1.5 text-2xl"),
  h2: heading("h2", "border-line border-b pb-1 text-xl"),
  h3: heading("h3", "text-lg"),
  h4: heading("h4", "text-base"),
  h5: heading("h5", "text-sm"),
  h6: heading("h6", "text-muted-fg text-sm"),
  ul: ({ children }) => <ul className="my-2 list-outside list-disc ps-6">{children}</ul>,
  ol: ({ children, start }) => <ol start={start} className="my-2 list-outside list-decimal ps-7">{children}</ol>,
  li: ({ children }) => <li className="my-1 wrap-anywhere [&>p]:my-1">{children}</li>,
  img: ({ src, alt }) => <PageImage src={typeof src === "string" ? src : ""} alt={alt ?? ""} />,
  // O `srcset` carregaria outra imagem por fora do daemon.
  picture: ({ children }) => <>{children}</>,
  source: () => null,
  "av-file": PageLink,
  "av-callout": ({ kind, children }: Record<string, unknown>) => <Callout kind={kind as CalloutKind}>{children as ReactNode}</Callout>,
  blockquote: ({ children }) => <Callout>{children}</Callout>,
  details: ({ children, open }) => (
    <details open={open} className="border-line my-4 rounded-lg border px-4 open:pb-3 [&[open]>summary]:mb-3 [&[open]>summary]:rounded-b-none [&[open]>summary]:border-b [&[open]>summary>svg]:rotate-90">
      {children}
    </details>
  ),
  summary: ({ children }) => (
    // O raio vai escrito: o `<details>` põe um elemento do navegador no meio, e o `inherit` pegaria zero. Menos a borda de 1px.
    <summary className="bg-muted border-line -mx-4 flex cursor-pointer list-none items-center gap-2 rounded-[calc(var(--ui-radius)-1px)] px-3 py-2 font-semibold select-none hover:text-primary [&::-webkit-details-marker]:hidden">
      <ChevronRightIcon aria-hidden className="text-muted-fg size-4 shrink-0 transition-transform motion-reduce:transition-none" />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </summary>
  ),
};

const CALLOUTS: Record<CalloutKind, { Icon: LucideIcon; color: string }> = {
  note: { Icon: InfoIcon, color: "var(--av-accent-blue)" },
  tip: { Icon: LightbulbIcon, color: "var(--av-accent-green)" },
  important: { Icon: MessageSquareWarningIcon, color: "var(--av-accent-violet)" },
  warning: { Icon: TriangleAlertIcon, color: "var(--av-accent-amber)" },
  caution: { Icon: OctagonAlertIcon, color: "var(--ui-destructive)" },
};

/** Uma citação ou, com `kind`, um destaque: faixa com o ícone ao lado do texto, na cor do tipo. */
function Callout({ kind, children }: { kind?: CalloutKind; children?: ReactNode }) {
  const { t } = useTranslation();
  const known = kind && Object.hasOwn(CALLOUTS, kind) ? kind : undefined;
  const { Icon, color } = known ? CALLOUTS[known] : { Icon: QuoteIcon, color: "var(--ui-muted-foreground)" };
  const Tag = known ? "div" : "blockquote";
  return (
    <Tag role={known && "note"} aria-label={known && t(`taskFiles.callout.${known}`)} className="my-4 flex overflow-hidden rounded-lg"
      style={{ backgroundColor: `color-mix(in oklab, ${color} 12%, transparent)` }}>
      <span title={known && t(`taskFiles.callout.${known}`)} className="flex w-10 shrink-0 items-center justify-center"
        style={{ color, backgroundColor: `color-mix(in oklab, ${color} 22%, transparent)` }}>
        <Icon aria-hidden className="size-4" />
      </span>
      <div className="min-w-0 flex-1 px-4 py-3 [&>*]:my-2 [&>*:first-child]:mt-0 [&>*:last-child]:mb-0">{children}</div>
    </Tag>
  );
}

function PageLink(props: Record<string, unknown>) {
  const page = useContext(PageContext);
  const path = typeof props.path === "string" ? props.path : "";
  const line = Number(props.line) || undefined;
  const showImage = useShowImage(page?.scope, path);
  if (!page || !path) return <span>{props.children as ReactNode}</span>;
  const follow = () => {
    if (path.startsWith("#")) page.jump(path.slice(1));
    else if (IMAGE.test(path)) void showImage();
    else page.open(path, line);
  };
  // A miniatura já é um botão, que a ampliaria: dentro de um link, vale o link.
  if (hasLocalImage(props.children as ReactNode)) {
    return <span onClickCapture={(event) => { event.preventDefault(); event.stopPropagation(); follow(); }}>{props.children as ReactNode}</span>;
  }
  return (
    <PlainButton title={path} className="text-primary wrap-anywhere text-start font-medium underline"
      onClick={follow}>
      {props.children as ReactNode}
    </PlainButton>
  );
}

const IMAGE = /\.(png|jpe?g|gif|webp|svg|avif|bmp|ico)$/i;

const hasLocalImage = (node: ReactNode): boolean => {
  if (Array.isArray(node)) return node.some(hasLocalImage);
  if (!node || typeof node !== "object" || !("props" in node)) return false;
  const { src, children } = node.props as { src?: unknown; children?: ReactNode };
  return (typeof src === "string" && src.startsWith("/") && !src.startsWith("//")) || hasLocalImage(children);
};

/** Um link para uma imagem a amplia: o editor de texto não a abre. */
function useShowImage(scope: FileScope | undefined, path: string) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const gallery = useGallery();
  return async () => {
    if (!scope) return;
    try {
      const blob = await client.fetchQuery({ ...imageQuery(scope, path), staleTime: 60_000 });
      gallery?.open({ key: `link:${path}`, name: path.slice(path.lastIndexOf("/") + 1), blob, path });
    } catch (error) {
      toast.error(t("workItems.image.error"), { description: (error as Error).message });
    }
  };
}

const imageQuery = (scope: FileScope, path: string) => ({
  queryKey: [`${scope.kind}-file-image`, scope.id, path],
  queryFn: () => (scope.kind === "task" ? api.taskFileImage(scope.id, path) : api.projectFileImage(scope.id, path)),
  gcTime: 60_000,
  retry: false,
});

function PageImage({ src, alt }: { src: string; alt: string }) {
  const page = useContext(PageContext);
  const url = externalHttpsUrl(src);
  // Como na conversa (ADR 0030), uma imagem de fora não carrega sozinha.
  if (url) return <ImageCard url={url.href} alt={alt} note={url.host} />;
  let path = src.replace(/^\/+/, "").replace(/[?#].*$/, "");
  try { path = decodeURIComponent(path); } catch { /* `%` solto no nome: vale como está. */ }
  if (!page || !src.startsWith("/") || !path) return alt ? <span className="text-muted-fg">{alt}</span> : null;
  return <LocalImage scope={page.scope} path={path} alt={alt} />;
}

function LocalImage({ scope, path, alt }: { scope: FileScope; path: string; alt: string }) {
  const { t } = useTranslation();
  const image = useQuery(imageQuery(scope, path));
  const src = useObjectUrl(image.data);
  if (image.isError) return <ImageCard alt={alt || path} note={image.error.message} failed />;
  if (!src) return <span role="status" className="av-shimmer text-muted-fg block text-xs">{t("workItems.image.loading")}</span>;
  return <LoadedImage src={src} blob={image.data} path={path} alt={alt} />;
}

/** Onde cada página estava, para voltar ao mesmo ponto ao trocar de aba. */
const scrolls = new Map<string, number>();

export default function FileMarkdown({ scope, path, text, zoom, label, open }: {
  scope: FileScope; path: string; text: string; zoom: number; label: string; open: Page["open"];
}) {
  const box = useRef<HTMLElement>(null);
  const latest = useRef(open);
  useEffect(() => { latest.current = open; });
  const { kind, id } = scope;
  const key = `${kind}:${id}:${path}`;
  // De layout: a limpeza de um efeito comum roda com a página já fora da tela, onde a rolagem é zero.
  useLayoutEffect(() => {
    const el = box.current!;
    el.scrollTop = scrolls.get(key) ?? 0;
    return () => void scrolls.set(key, el.scrollTop);
  }, [key]);
  // A página cresce ou encolhe: sem isto, o trecho que se lia sai da tela.
  const size = useRef({ zoom, height: 0 });
  useLayoutEffect(() => {
    const el = box.current!;
    if (size.current.zoom !== zoom && size.current.height) el.scrollTop *= el.scrollHeight / size.current.height;
    size.current = { zoom, height: el.scrollHeight };
  });
  const page = useMemo<Page>(() => ({
    scope: { kind, id },
    open: (target, line) => latest.current(target, line),
    jump: (anchor) => {
      const marks = [...(box.current?.querySelectorAll<HTMLElement>("[id], [name], [data-anchor]") ?? [])];
      // O sanitizador do Markdown põe um prefixo no `id` escrito no texto.
      const named = (el: HTMLElement) => [el.id, el.getAttribute("name") ?? ""].some((name) => name.replace(/^user-content-/, "") === anchor);
      const titles = marks.filter((el) => el.dataset.anchor !== undefined);
      const target = marks.find(named) ?? titles[anchorIndex(titles.map((el) => el.dataset.anchor!), anchor.toLowerCase())];
      // Dentro de um bloco fechado não há para onde rolar.
      for (let el = target?.closest("details") ?? null; el; el = el.parentElement?.closest("details") ?? null) el.open = true;
      target?.scrollIntoView({ block: "start" });
    },
  }), [kind, id]);
  const plugins = useMemo(() => [callouts, [relativeFiles, path] as [typeof relativeFiles, string]], [path]);
  const body = useMemo(() => markdownPage(text), [text]);
  return (
    <article ref={box} aria-label={label} tabIndex={0} className="av-file-page h-full overflow-auto select-text [&>*>*]:[zoom:var(--av-file-zoom)]">
      <PageContext value={page}>
        <ImageGallery>
          <Markdown text={body} components={components} extraRemark={plugins} className="mx-auto max-w-4xl px-6 py-5 wrap-anywhere" />
        </ImageGallery>
      </PageContext>
    </article>
  );
}
