// O índice faz parte do fundo da conversa: sem caixa, borda nem sombra. Aberto por cima, só o trecho de texto que ele cobre some.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { CircleHelpIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { entryPreview, type IndexEntry } from "@/lib/conversation-index";
import { cx } from "@/lib/cx";
import { dateTimeShort } from "@/lib/format";
import { scaleOf } from "@/lib/scale";
import { STATUS_BG, StatusDot } from "./StatusBadge";
import { PlainButton } from "@/components/PlainButton";
import type { Origin } from "@/lib/origin";
import { OriginSelect } from "./OriginSelect";

/** Espaço ao lado da coluna em que a lista cabe sem espremer os nomes, e a largura máxima dela, em px. */
const LIST_MIN = 216;
const LIST_MAX = 304;
const GAP = 12;
/** Área estreita demais até para os traços. */
const NARROW = 560;
/** A lista aberta por cima: a largura preferida e a menor que ainda vale a pena para não cobrir o texto. */
const OVER_MAX = 340;
const OVER_MIN = 256;
/** O respiro da coluna do texto (`md:px-8` em `ConversationScroll`). */
const COLUMN_PADDING = 32;
/** A prévia ao lado da lista, e o espaço mínimo para ela aparecer. */
const PEEK_MAX = 360;
const PEEK_MIN = 200;
/** Esperas do mouse, em ms: para nada abrir nem sumir só de passar por perto. */
const OPEN_DELAY = 90;
const CLOSE_DELAY = 220;
const FADE = 150;
const PEEK_DELAY = 350;

export type IndexRoom = { kind: "list"; width: number; start: number } | { kind: "ticks" } | { kind: "none" };

export function indexRoom(area: number, column: number): IndexRoom {
  const side = (area - column) / 2 - GAP * 2;
  if (side >= LIST_MIN) {
    const width = Math.min(LIST_MAX, side);
    return { kind: "list", width, start: side + GAP - width };
  }
  return area > 0 && area < NARROW ? { kind: "none" } : { kind: "ticks" };
}

/** A largura da lista aberta por cima, e se ela cobre o texto da conversa. */
export function overList(area: number, column: number): { width: number; covers: boolean } {
  const margin = (area - column) / 2 + COLUMN_PADDING - GAP;
  return margin >= OVER_MIN ? { width: Math.min(OVER_MAX, margin), covers: false } : { width: OVER_MAX, covers: true };
}

/** A área que rola e a coluna do texto, medidas. */
function useSizes(viewport: HTMLElement | null) {
  const [sizes, setSizes] = useState<{ area: number; column: number }>();
  useLayoutEffect(() => {
    // A marca é de `ConversationScroll`: o pai da lista de mensagens pode ser um `display: contents`, sem largura.
    const column = viewport?.querySelector<HTMLElement>("[data-conversation-column]");
    if (!viewport || !column) return;
    const measure = () => {
      const next = { area: viewport.clientWidth, column: column.offsetWidth };
      setSizes((was) => (was?.area === next.area && was.column === next.column ? was : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(viewport);
    observer.observe(column);
    return () => observer.disconnect();
  }, [viewport]);
  return sizes;
}

interface Props {
  entries: readonly IndexEntry[];
  current: number;
  /** Mensagens que a busca encontrou; `null` sem busca. */
  found: ReadonlySet<string> | null;
  /** A primeira mensagem nova: a linha entra antes dela. */
  newFrom: string | undefined;
  onOpen: (entry: IndexEntry) => void;
  /** O filtro "Quem pediu" e as origens que a conversa tem, mais a escolhida; com uma só e sem filtro, ele não aparece. */
  origin: Origin | undefined;
  origins: readonly Origin[];
  onOrigin: (origin: Origin | undefined) => void;
}

const hits = (entry: IndexEntry, found: ReadonlySet<string> | null) =>
  found ? entry.messages.filter((id) => found.has(id)).length : 0;

/** Só o que o usuário escreveu tem destaque; o resto é o que aconteceu entre um pedido e outro. */
const isMinor = (entry: IndexEntry) => entry.kind !== "request" || (!!entry.note && entry.note !== "answer") || (entry.origin !== "user" && entry.origin !== "unknown");

function Tick({ entry, current, found }: { entry: IndexEntry; current: boolean; found: boolean }) {
  return (
    <span aria-hidden className={cx(
      "h-[3px] shrink-0 rounded-pill",
      current ? "w-4.5" : isMinor(entry) ? "w-2" : "w-3",
      found || current ? "bg-primary"
        : entry.asking ? "bg-waiting"
          : entry.status === "failed" || entry.status === "running" ? STATUS_BG[entry.status] : "bg-muted-fg/40",
    )} />
  );
}

/** O rótulo do que não é um pedido e o texto da linha. */
function useWording() {
  const { t } = useTranslation();
  return (entry: IndexEntry) => {
    const tag = entry.author ?? (entry.note ? t(`conversationNav.note.${entry.note}`)
      : entry.kind === "subtask" ? t("conversationNav.subtaskTag")
        : entry.kind === "request" && entry.origin !== "user" && entry.origin !== "unknown" ? t(`origin.one.${entry.origin}`)
        : entry.kind === "delivery" && entry.text ? (entry.results === 0 ? t("comms.tag.notice") : t("conversationNav.result", { count: entry.results ?? 1 })) : null);
    return {
      tag,
      text: entry.text || t(`conversationNav.${entry.kind === "request" ? "attachment" : entry.kind === "subtask" ? "subtaskTag" : entry.kind}`),
      status: entry.asking ? t("conversationNav.asking") : entry.status && t(`task.status.${entry.status}`),
    };
  };
}

function IndexList({ entries, current, found, newFrom, onOpen, onPoint, origin, origins, onOrigin }: Props & {
  /** A linha sob o mouse ou com o foco do teclado; `null` ao sair dela. */
  onPoint: (entry: IndexEntry | null, row?: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const wording = useWording();
  const list = useRef<HTMLOListElement>(null);
  // A linha atual fica à vista na lista, sem mexer na rolagem da conversa.
  useEffect(() => {
    const box = list.current?.parentElement;
    const row = list.current?.querySelector<HTMLElement>("[aria-current]");
    if (!box || !row) return;
    const a = box.getBoundingClientRect();
    const b = row.getBoundingClientRect();
    if (b.top < a.top || b.bottom > a.bottom) box.scrollTop += b.top - a.top - a.height / 2;
  }, [current]);
  return (
    <>
    {(origins.length > 1 || origin) && <OriginSelect value={origin} options={origins} onChange={onOrigin} className="mb-1 h-7 min-h-0 w-full min-w-0 border-transparent bg-transparent ps-1.5 pe-2 text-xs shadow-none" />}
    {entries.length === 0 && <p role="status" className="text-muted-fg ps-1.5 text-xs">{t("conversationNav.filterEmpty")}</p>}
    <ol ref={list} className="flex flex-col" onPointerLeave={() => onPoint(null)}>
      {entries.map((entry, index) => {
        const matches = hits(entry, found);
        const { tag, text, status } = wording(entry);
        const minor = isMinor(entry);
        const here = index === current;
        // O que deu certo não leva marca: à vista fica o que falhou, o que roda e o que espera.
        const spelled = entry.asking || entry.status === "failed";
        return (
          <li key={entry.key}>
            {newFrom !== undefined && entry.messages.includes(newFrom) && (
              <span aria-hidden className="text-primary flex items-center gap-2 py-1 ps-2 text-[0.6875rem]">
                <span className="border-primary/50 flex-1 border-t" />{t("conversationNav.new")}<span className="border-primary/50 flex-1 border-t" />
              </span>
            )}
            <Button
              aria-current={here ? "true" : undefined}
              onClick={() => onOpen(entry)}
              onPointerEnter={(event) => { if (event.pointerType === "mouse") onPoint(entry, event.currentTarget); }}
              onFocus={(event) => { if (event.currentTarget.matches(":focus-visible")) onPoint(entry, event.currentTarget); }}
              onBlur={() => onPoint(null)}
              className={cx(
                "hover:text-fg flex h-auto w-full min-w-0 items-center justify-start gap-0 rounded-none border-0 bg-transparent py-1 ps-1.5 pe-2 text-start font-normal shadow-none hover:bg-transparent",
                minor ? "text-[0.6875rem]" : "text-xs",
                here ? "text-fg font-semibold" : minor ? "text-muted-fg" : "text-fg/85",
                found && !matches && "opacity-45",
              )}
            >
              <span className="flex w-7 shrink-0 items-center"><Tick entry={entry} current={here} found={matches > 0} /></span>
              <span className={cx("min-w-0 flex-1 truncate", minor && "ps-2.5")}>
                {tag && <span className="opacity-75">{tag} · </span>}{text}
              </span>
              {matches > 0 && <span aria-hidden className="bg-primary/20 text-fg ms-1.5 shrink-0 rounded-pill px-1.5 text-[0.6875rem] tabular-nums">{matches}</span>}
              {status && spelled && (
                <span className={cx("ms-2 flex shrink-0 items-center gap-1 text-[0.6875rem] font-normal", entry.asking ? "text-waiting" : "text-failed")}>
                  {entry.asking && <CircleHelpIcon aria-hidden className="size-3" />}{status}
                </span>
              )}
              {status && !spelled && (
                <>
                  {entry.status && entry.status !== "completed" && <span className="ms-2 flex shrink-0"><StatusDot status={entry.status} /></span>}
                  <span className="sr-only">{status}</span>
                </>
              )}
            </Button>
          </li>
        );
      })}
    </ol>
    </>
  );
}

/** A linha apontada e a altura dela, depois de o mouse parar: passar direto pela lista não cobre a conversa. */
function usePeek() {
  const [peek, setPeek] = useState<{ key: string; top: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const point = useCallback((entry: IndexEntry | null, row?: HTMLElement) => {
    clearTimeout(timer.current);
    // De uma linha para a outra a prévia troca na hora; o pequeno prazo para sumir cobre o vão entre elas.
    timer.current = setTimeout(() => setPeek(() => {
      const root = row?.closest("nav");
      return entry && row && root ? { key: entry.key, top: (row.getBoundingClientRect().top - root.getBoundingClientRect().top) / scaleOf(root) } : null;
    }), entry && !peek ? PEEK_DELAY : entry ? 0 : FADE);
  }, [peek]);
  const hide = useCallback(() => { clearTimeout(timer.current); setPeek(null); }, []);
  return { peek, point, hide };
}

/** O pedido inteiro e o começo da conclusão, soltos ao lado da lista. Quem usa leitor de tela já tem a linha. */
function Peek({ entry, messages, top, start, width }: {
  entry: IndexEntry; messages: ReadonlyArray<UIMessage>; top: number; start: number; width: number;
}) {
  const { status, text } = useWording()(entry);
  const { request, reply } = entryPreview(entry, messages);
  const box = useRef<HTMLDivElement>(null);
  const [y, setY] = useState(top);
  useLayoutEffect(() => {
    const room = box.current?.offsetParent?.clientHeight ?? 0;
    setY(Math.max(GAP, Math.min(top, room - (box.current?.offsetHeight ?? 0) - GAP)));
  }, [top, request, reply]);
  const foot = [status, Number.isNaN(entry.at) ? null : dateTimeShort(new Date(entry.at).toISOString())].filter(Boolean).join(" · ");
  return (
    <div ref={box} aria-hidden data-index-peek style={{ insetInlineStart: start, width, top: y }}
      className="before:bg-bg pointer-events-none absolute isolate transition-opacity duration-150 before:absolute before:-inset-10 before:-z-10 before:blur-lg starting:opacity-0">
      <p className="text-fg line-clamp-6 text-sm font-medium wrap-anywhere whitespace-pre-line">{request || text}</p>
      {reply && <p className="text-muted-fg mt-1.5 line-clamp-4 text-xs leading-relaxed wrap-anywhere">{reply}</p>}
      {foot && <p className="text-muted-fg mt-2 text-[0.6875rem]">{foot}</p>}
    </div>
  );
}

const scroller = "pointer-events-auto absolute top-0 max-h-full overflow-y-auto overscroll-contain py-4 [scrollbar-width:none] [mask-image:linear-gradient(transparent,#000_1rem,#000_calc(100%-1rem),transparent)]";

/** O índice ao lado da conversa: a lista quando sobra espaço, ou traços que se abrem nela. */
export function ConversationIndex({ viewport, compact, messages, ...props }: Props & {
  viewport: HTMLElement | null; compact: boolean; messages: ReadonlyArray<UIMessage>;
}) {
  const { t } = useTranslation();
  const sizes = useSizes(viewport);
  const { area, column } = sizes ?? { area: 0, column: 0 };
  const room: IndexRoom = sizes ? indexRoom(area, column) : { kind: "ticks" };
  const [phase, setPhase] = useState<"closed" | "open" | "closing">("closed");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const { peek, point, hide } = usePeek();
  const { entries, current, found } = props;
  // Com o filtro, a lista curta continua à vista: é nela que ele se desfaz.
  if ((entries.length < 2 && !props.origin) || room.kind === "none") return null;

  const open = (delay: number) => {
    clearTimeout(timer.current);
    if (delay && phase === "closed") timer.current = setTimeout(() => setPhase("open"), delay);
    else setPhase("open");
  };
  const close = (delay: number) => {
    clearTimeout(timer.current);
    if (phase === "closed") return;
    timer.current = setTimeout(() => {
      hide();
      setPhase("closing");
      timer.current = setTimeout(() => setPhase("closed"), FADE);
    }, delay);
  };

  const label = t("conversationNav.index");
  const fixed = room.kind === "list" && !compact ? room : null;
  const over = overList(area, column);
  const shown = fixed || phase !== "closed";
  const peekStart = (fixed ? fixed.start + fixed.width : over.width) + GAP * 2;
  const peekWidth = Math.min(PEEK_MAX, area - peekStart - GAP * 2);
  const peeked = shown && peek && peekWidth >= PEEK_MIN ? entries.find((entry) => entry.key === peek.key) : undefined;
  const preview = peeked && <Peek entry={peeked} messages={messages} top={peek!.top} start={peekStart} width={peekWidth} />;

  if (fixed) {
    return (
      <nav aria-label={label} className="absolute inset-0" onKeyDown={(event) => { if (event.key === "Escape") hide(); }}>
        {preview}
        <div className={scroller} style={{ insetInlineStart: fixed.start, width: fixed.width }}>
          <IndexList {...props} onPoint={point} onOpen={(entry) => { hide(); props.onOpen(entry); }} />
        </div>
      </nav>
    );
  }
  return (
    <nav
      aria-label={label}
      className="absolute inset-0"
      onPointerEnter={(event) => { if (event.pointerType === "mouse") open(OPEN_DELAY); }}
      onPointerLeave={() => close(CLOSE_DELAY)}
      onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) close(0); }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || phase !== "open") return;
        event.stopPropagation();
        close(0);
      }}
    >
      <PlainButton
        aria-label={label}
        aria-expanded={phase === "open"}
        onClick={() => open(0)}
        className={cx(
          "pointer-events-auto absolute start-0 top-4 flex max-h-[calc(100%-2rem)] w-7 cursor-pointer flex-col items-start overflow-hidden px-1.5 py-1 transition-opacity duration-150",
          phase === "open" && "opacity-0",
        )}
      >
        {/* Vazio pelo filtro, um traço ainda mostra onde abrir a lista para tirá-lo. */}
        {entries.length === 0 && <span aria-hidden className="bg-muted-fg/40 h-[3px] w-3 rounded-pill" />}
        {entries.map((entry, index) => (
          <span key={entry.key} className="flex min-h-1 shrink basis-2.5 items-center">
            <Tick entry={entry} current={index === current} found={hits(entry, found) > 0} />
          </span>
        ))}
      </PlainButton>
      {shown && (
        <div className={cx("absolute inset-0 transition-opacity duration-150 starting:opacity-0", phase === "closing" && "opacity-0")}>
          {over.covers && (
            <div data-index-veil className="bg-bg/90 absolute inset-y-0 start-0 [mask-image:linear-gradient(90deg,#000_78%,transparent)] backdrop-blur-sm rtl:[mask-image:linear-gradient(-90deg,#000_78%,transparent)]"
              style={{ width: over.width + 60 }} />
          )}
          {/* Antes da lista, para o fundo da prévia não apagar o fim das linhas. */}
          {preview}
          <div className={cx(scroller, "start-0")} style={{ width: over.width }}>
            <IndexList {...props} onPoint={point} onOpen={(entry) => { close(0); props.onOpen(entry); }} />
          </div>
        </div>
      )}
    </nav>
  );
}
