import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { BellIcon, CircleHelpIcon, CornerDownRightIcon, InboxIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { IndexEntry } from "@/lib/conversation-index";
import { cx } from "@/lib/cx";
import { STATUS_BG, StatusDot } from "./StatusBadge";

/** Espaço ao lado da coluna em que a lista cabe sem espremer os nomes, e a largura máxima dela, em px. */
const LIST_MIN = 216;
const LIST_MAX = 304;
const GAP = 12;
/** Área estreita demais até para os traços. */
const NARROW = 560;

export type IndexRoom = { kind: "list"; width: number; start: number } | { kind: "ticks" } | { kind: "none" };

export function indexRoom(area: number, column: number): IndexRoom {
  const side = (area - column) / 2 - GAP * 2;
  if (side >= LIST_MIN) {
    const width = Math.min(LIST_MAX, side);
    return { kind: "list", width, start: side + GAP - width };
  }
  return area > 0 && area < NARROW ? { kind: "none" } : { kind: "ticks" };
}

/** O espaço livre ao lado da coluna do texto, medido na área que rola. */
function useRoom(viewport: HTMLElement | null): IndexRoom {
  const [room, setRoom] = useState<IndexRoom>({ kind: "ticks" });
  useLayoutEffect(() => {
    const column = viewport?.querySelector("ol")?.parentElement;
    if (!viewport || !column) return;
    const measure = () => {
      const next = indexRoom(viewport.clientWidth, column.offsetWidth);
      setRoom((was) => (JSON.stringify(was) === JSON.stringify(next) ? was : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(viewport);
    return () => observer.disconnect();
  }, [viewport]);
  return room;
}

interface Props {
  entries: readonly IndexEntry[];
  current: number;
  /** Mensagens que a busca encontrou; `null` sem busca. */
  found: ReadonlySet<string> | null;
  /** A primeira mensagem nova: a linha entra antes dela. */
  newFrom: string | undefined;
  onOpen: (entry: IndexEntry) => void;
}

const hits = (entry: IndexEntry, found: ReadonlySet<string> | null) =>
  found ? entry.messages.filter((id) => found.has(id)).length : 0;

function IndexList({ entries, current, found, newFrom, onOpen }: Props) {
  const { t } = useTranslation();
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
    <ol ref={list} className="flex flex-col">
      {entries.map((entry, index) => {
        const matches = hits(entry, found);
        const text = entry.text || t(`conversationNav.${entry.kind === "request" ? "attachment" : entry.kind}`);
        const Icon = entry.kind === "subtask" ? CornerDownRightIcon : entry.kind === "delivery" ? InboxIcon : entry.kind === "agent" ? BellIcon : null;
        const status = entry.asking ? t("conversationNav.asking") : entry.status && t(`task.status.${entry.status}`);
        return (
          <li key={entry.key}>
            {newFrom !== undefined && entry.messages.includes(newFrom) && (
              <span aria-hidden className="text-primary flex items-center gap-2 py-1 text-[0.6875rem]">
                <span className="border-primary/50 flex-1 border-t" />{t("conversationNav.new")}<span className="border-primary/50 flex-1 border-t" />
              </span>
            )}
            <Button
              aria-current={index === current ? "true" : undefined}
              title={status ? `${text} · ${status}` : text}
              onClick={() => onOpen(entry)}
              className={cx(
                "flex h-auto w-full min-w-0 items-center justify-start gap-1.5 rounded-none border-0 border-s-2 bg-transparent py-1 pe-2 text-start text-xs font-normal shadow-none hover:bg-muted",
                entry.kind === "subtask" ? "ps-4" : "ps-2.5",
                index === current ? "border-primary text-fg bg-muted/60" : "border-line text-muted-fg",
                found && !matches && "opacity-45",
              )}
            >
              {Icon && <Icon aria-hidden className="size-3 shrink-0" />}
              <span className="min-w-0 flex-1 truncate">{text}</span>
              {matches > 0 && <span aria-hidden className="bg-primary/20 text-fg shrink-0 rounded-pill px-1.5 text-[0.6875rem] tabular-nums">{matches}</span>}
              {/* O pedido que deu certo não leva marca: à vista fica o que falhou, o que roda e o que espera. */}
              {entry.asking ? <CircleHelpIcon aria-hidden className="text-waiting size-3.5 shrink-0" /> : entry.status && (entry.kind === "subtask" || entry.status !== "completed") && <StatusDot status={entry.status} />}
              {status && <span className="sr-only">{status}</span>}
            </Button>
          </li>
        );
      })}
    </ol>
  );
}

const box = "pointer-events-auto absolute top-4 max-h-[calc(100%-2rem)] overflow-y-auto overscroll-contain";

/** O índice ao lado da conversa: a lista quando sobra espaço, ou traços que a abrem por cima. */
export function ConversationIndex({ viewport, compact, ...props }: Props & { viewport: HTMLElement | null; compact: boolean }) {
  const { t } = useTranslation();
  const room = useRoom(viewport);
  const [open, setOpen] = useState(false);
  const { entries, current, found } = props;
  if (entries.length < 2 || room.kind === "none") return null;
  const label = t("conversationNav.index");
  if (room.kind === "list" && !compact) {
    return (
      <nav aria-label={label} className={box} style={{ insetInlineStart: room.start, width: room.width }}>
        <h3 aria-hidden className="text-muted-fg ps-2.5 pb-1.5 text-xs font-medium">{label}</h3>
        <IndexList {...props} />
      </nav>
    );
  }
  return (
    <nav
      aria-label={label}
      className="pointer-events-auto absolute start-0 top-4 flex max-h-[calc(100%-2rem)] min-h-0"
      onPointerLeave={() => setOpen(false)}
      onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false); }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.stopPropagation();
        setOpen(false);
      }}
    >
      <button
        type="button"
        aria-label={label}
        aria-expanded={open}
        onPointerEnter={(event) => { if (event.pointerType === "mouse") setOpen(true); }}
        onClick={() => setOpen(true)}
        className={cx("flex min-h-0 w-7 cursor-pointer flex-col items-start overflow-hidden px-1.5 py-1", open && "invisible")}
      >
        {entries.map((entry, index) => (
          <span key={entry.key} className="flex min-h-1 shrink basis-2.5 items-center">
            <span className={cx(
              "h-[3px] rounded-pill",
              index === current ? "w-4" : entry.kind === "subtask" ? "w-2" : "w-3",
              hits(entry, found) > 0 || index === current ? "bg-primary"
                : entry.asking ? "bg-waiting"
                  : entry.status === "failed" || entry.status === "running" ? STATUS_BG[entry.status] : "bg-muted-fg/40",
            )} />
          </span>
        ))}
      </button>
      {open && (
        <div className="border-line bg-bg absolute start-1 top-0 max-h-[min(32rem,70vh)] w-72 overflow-y-auto overscroll-contain rounded-lg border py-2 shadow-lg">
          <IndexList {...props} onOpen={(entry) => { setOpen(false); props.onOpen(entry); }} />
        </div>
      )}
    </nav>
  );
}
