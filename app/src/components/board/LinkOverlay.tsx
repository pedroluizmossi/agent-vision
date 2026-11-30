import { useEffect, useState, type RefObject } from "react";
import { isSettled, type TaskStatus } from "@/api";
import { cx } from "@/lib/cx";
import { boxOf, linkPath, visibleBox, type Box } from "@/lib/link-geometry";

/** Quais vínculos viram linha: só tarefas ativas (ainda não acabaram), todas, ou nenhuma. */
export type LinkMode = "active" | "all" | "none";

interface Link {
  key: string;
  task: string;
  status: TaskStatus;
  path: string;
  from: { x: number; y: number };
  to: { x: number; y: number };
  hidden: boolean;
}

const STROKE: Record<TaskStatus, string> = {
  queued: "text-queued",
  running: "text-running",
  waiting: "text-waiting",
  blocked: "text-blocked",
  review: "text-review",
  completed: "text-completed",
  failed: "text-failed",
  cancelled: "text-cancelled",
};

/** As áreas que rolam entre o cartão e a área das linhas, da externa à interna. */
function clipsOf(el: Element, root: Element, origin: { left: number; top: number }): Box[] {
  const clips: Box[] = [];
  for (let node = el.parentElement; node && node !== root; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (/(auto|scroll|hidden|clip)/.test(style.overflowX + style.overflowY)) {
      clips.unshift(boxOf(node.getBoundingClientRect(), origin));
    }
  }
  return clips;
}

function measure(root: HTMLElement, mode: LinkMode): Link[] {
  const origin = root.getBoundingClientRect();
  const items = new Map<string, Element>();
  for (const el of root.querySelectorAll<HTMLElement>("[data-work-item]")) {
    if (!items.has(el.dataset.workItem!)) items.set(el.dataset.workItem!, el);
  }
  const links: Link[] = [];
  for (const card of root.querySelectorAll<HTMLElement>("[data-task-card][data-source]")) {
    const status = card.dataset.status as TaskStatus | undefined;
    const key = card.dataset.source!;
    const item = items.get(key);
    if (!item || !status || (mode === "active" && isSettled(status))) continue;
    const ends = [item, card].map((el) =>
      visibleBox(boxOf(el.getBoundingClientRect(), origin), clipsOf(el, root, origin)),
    );
    const { path, from, to } = linkPath(ends[0]!.box, ends[1]!.box);
    links.push({ key, task: card.dataset.taskCard!, status, path, from, to, hidden: ends[0]!.hidden || ends[1]!.hidden });
  }
  return links;
}

/**
 * Linhas entre os cartões do board de work items (`data-work-item`) e as tarefas que saíram deles
 * (`data-source` no cartão da tarefa). Mede o DOM a cada quadro em que algo mudou: rolagem,
 * tamanho dos painéis ou cartões que entram e saem. A linha de uma tarefa rodando anda.
 */
export function LinkOverlay({ area, mode, focus }: {
  area: RefObject<HTMLElement | null>;
  mode: LinkMode;
  /** Item (`provedor:id`) sob o ponteiro: as linhas dele ficam em destaque. */
  focus: string | null;
}) {
  const [links, setLinks] = useState<Link[]>([]);
  useEffect(() => {
    const root = area.current;
    if (!root || mode === "none") {
      setLinks([]);
      return;
    }
    let frame = 0;
    let last = "";
    const update = () => {
      frame = 0;
      const next = measure(root, mode);
      const signature = JSON.stringify(next);
      if (signature === last) return;
      last = signature;
      setLinks(next);
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    schedule();
    const resize = new ResizeObserver(schedule);
    resize.observe(root);
    for (const panel of root.querySelectorAll("[data-link-panel]")) resize.observe(panel);
    const mutations = new MutationObserver(schedule);
    mutations.observe(root, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["data-status", "data-source", "data-work-item", "style", "data-collapsed"],
    });
    root.addEventListener("scroll", schedule, true);
    window.addEventListener("resize", schedule);
    return () => {
      cancelAnimationFrame(frame);
      resize.disconnect();
      mutations.disconnect();
      root.removeEventListener("scroll", schedule, true);
      window.removeEventListener("resize", schedule);
    };
  }, [area, mode]);

  if (links.length === 0) return null;
  return (
    <svg aria-hidden data-link-overlay="" className="pointer-events-none absolute inset-0 z-10 size-full overflow-visible">
      {links.map((link) => {
        const dim = focus !== null && focus !== link.key;
        const strong = focus === link.key;
        return (
          <g
            key={`${link.key}-${link.task}`}
            data-link={link.key}
            data-task={link.task}
            data-status={link.status}
            className={cx(STROKE[link.status], "transition-opacity", dim ? "opacity-15" : isSettled(link.status) && !strong ? "opacity-40" : "opacity-90")}
          >
            <path
              d={link.path}
              fill="none"
              stroke="currentColor"
              strokeWidth={strong ? 2.5 : 1.5}
              strokeLinecap="round"
              strokeDasharray={link.hidden || link.status === "queued" ? "4 5" : undefined}
              className={cx(link.status === "running" && !link.hidden && "link-flow")}
            />
            <circle cx={link.from.x} cy={link.from.y} r={3} fill="currentColor" />
            <circle cx={link.to.x} cy={link.to.y} r={3} fill="currentColor" />
          </g>
        );
      })}
    </svg>
  );
}
