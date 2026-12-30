// Os terrenos do Mundo: o do usuário e o de cada equipe. A arte vem do pacote; textos, botões e estado são daqui.
import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Node, NodeProps } from "@xyflow/react";
import { useQuery } from "@tanstack/react-query";
import { AGENT_SHORT_LABEL, api, type NodeRef, type Service, type Task } from "@/api";
import { NowLine } from "@/components/NowLine";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { PlainButton } from "@/components/PlainButton";
import { StatusDot } from "@/components/StatusBadge";
import { waitText } from "@/components/WaitReason";
import { useNow } from "@/hooks/use-now";
import { questionsForUser } from "@/lib/asked-question";
import { activityMood, type CompanionMood } from "@/lib/companion";
import { cx } from "@/lib/cx";
import { useTaskActivity } from "@/lib/daemon";
import { COMMS_KEY, nodeKey } from "@/lib/comms";
import { count } from "@/lib/format";
import type { LiveHelper } from "@/lib/live-board";
import type { Phase } from "@/lib/live-presence";
import { partyEnd, type PlotState, type WorldActor, type WorldPlot } from "@/lib/live-world";
import type { Skin, Spot, Terrain } from "@/lib/skins";
import { sessionNow } from "../session-now";
import { PieceArt, PieceAt } from "./PieceArt";
import { mascotBox, WorldMascot } from "./WorldMascot";

/** A placa cresce até tantas vezes para continuar legível de longe. */
export const SIGN_GROWS = 1.5;
/** Com o projeto, o nome e o texto em duas linhas. */
const SIGN = 80;
/** Quanto ela sobe na borda de baixo do terreno. */
export const SIGN_LIFT = 8;
/** O espaço dela embaixo do terreno. */
export const SIGN_HEIGHT = SIGN * SIGN_GROWS;
/** Quantos subagentes cabem à vista no barco. */
const SEATED = 2;

export type HomeNode = Node<{ skin: Skin; services: Service[] }, "home">;
/** As placas são nós à parte: ficam por cima da luz do farol e de qualquer terreno. */
export type HomeSignsNode = Node<{ skin: Skin; services: Service[] }, "homeSigns">;
export type SignNode = Node<{ plot: WorldPlot; phase: Phase; project: string | null; hidden: number }, "sign">;
export type PlotNode = Node<{
  skin: Skin;
  terrain: Terrain;
  plot: WorldPlot;
  phase: Phase;
  opened: string | null;
  onOpen: (opened: WorldActor["open"]) => void;
  onHelper: (helper: LiveHelper) => void;
}, "plot">;

const Tag = ({ children, at: [x, y] }: { children: ReactNode; at: Spot }) => (
  <span className="av-world-sign bg-bg border-line absolute max-w-44 origin-top -translate-x-1/2 truncate rounded-pill border px-2.5 py-0.5 text-xs" style={{ left: x, top: y + 6 }}>{children}</span>
);

export function Home({ data: { skin, services } }: NodeProps<HomeNode>) {
  const { home, pieces } = skin;
  const { house, tower, mill } = home.places;
  return (
    <div className="relative" style={{ width: home.width, height: home.height }}>
      <PieceArt art={home} />
      <PieceAt art={pieces.house} at={house} />
      {services.length > 0 && <PieceAt art={pieces.mill} at={mill} />}
      <PieceAt art={pieces.tower} at={tower} />
    </div>
  );
}

export function HomeSigns({ data: { skin: { home }, services } }: NodeProps<HomeSignsNode>) {
  const { t } = useTranslation();
  const { house, mill } = home.places;
  return (
    <div className="pointer-events-none relative" style={{ width: home.width, height: home.height }}>
      <Tag at={house}><span className="font-medium">{t("live.world.you")}</span></Tag>
      {services.length > 0 && (
        <Tag at={mill}>{services.length === 1 ? [services[0]!.name, services[0]!.port].filter(Boolean).join(" · ") : t("live.world.services", { count: services.length })}</Tag>
      )}
    </div>
  );
}

/** O corpo, de pé no lugar dele. A figura tem margem para o que ele segura, e numa ilha cheia ela tomaria o clique do vizinho. */
const BODY = { width: 60, height: 98 };

/** Onde fica o botão de um mascote, do tamanho do corpo, e onde a figura inteira cai dentro dele. */
function hitBox(skin: Skin, [x, y]: Spot, small = false) {
  const zoom = small ? 0.45 : 1;
  const [width, height] = [BODY.width * zoom, BODY.height * zoom];
  const { foot } = mascotBox(skin, small);
  return {
    button: { left: x - width / 2, top: y - height, width, height },
    figure: { left: width / 2 - foot[0], top: height - foot[1] },
  };
}

/** Verdadeiro logo depois de a tarefa acabar bem. O que acabou há mais tempo, ao abrir a tela, já descansa. */
function useParty(task: Task | undefined): boolean {
  const end = partyEnd(task);
  const [past, setPast] = useState(() => Date.now());
  useEffect(() => {
    if (end <= past) return;
    const timer = setTimeout(() => setPast(Date.now()), Math.max(0, end - Date.now()) + 10);
    return () => clearTimeout(timer);
  }, [end, past]);
  return end > past;
}

function Actor({ skin, actor, from, at, selected, faded, onOpen, onPoint }: {
  skin: Skin;
  actor: WorldActor;
  /** Quem pediu, quando não foi quem começou a equipe. */
  from: string | null;
  at: Spot;
  selected: boolean;
  /** O ponteiro está em outra parte da equipe. */
  faded: boolean;
  onOpen: (open: WorldActor["open"]) => void;
  onPoint: (key: string | null) => void;
}) {
  const { t } = useTranslation();
  // A mesma consulta dos cartões do Canvas: o WebSocket a mantém em dia.
  const events = useTaskActivity(actor.task?.id ?? "", actor.mood == null && actor.task != null).data;
  const party = useParty(actor.task);
  const mood: CompanionMood = party ? "done" : actor.mood ?? activityMood(events);
  const hit = hitBox(skin, at);
  const label = [actor.name || t("session.untitled"), AGENT_SHORT_LABEL[actor.agent], t(`live.world.mood.${mood}`), from && t("live.world.from", { name: from })].filter(Boolean).join(" · ");
  const face = (
    <PlainButton
      aria-label={label} title={label} aria-pressed={selected} data-mood={mood}
      onClick={() => onOpen(actor.open)}
      onPointerEnter={() => onPoint(actor.key)} onPointerLeave={() => onPoint(null)} onFocus={() => onPoint(actor.key)} onBlur={() => onPoint(null)}
      style={hit.button}
      className={cx("nodrag absolute cursor-pointer rounded-md transition-opacity", selected && "ring-primary ring-2", faded && "opacity-45")}
    >
      <span className="pointer-events-none absolute" style={hit.figure}><WorldMascot skin={skin} agent={actor.agent} mood={mood} /></span>
    </PlainButton>
  );
  return actor.task ? <TaskMenu task={actor.task}>{face}</TaskMenu> : face;
}

/** Um arco entre dois pontos. */
const curve = ([ax, ay]: Spot, [bx, by]: Spot, lift: number) => `M${ax} ${ay}Q${(ax + bx) / 2} ${Math.min(ay, by) - lift} ${bx} ${by}`;
/** A altura do peito, de onde saem os arcos, para não riscar os rostos. */
const CHEST = 32;

/** De quem para quem foi o pedido, a partir do mascote apontado: até quem delegou a ele e até quem ele delegou. Por cima de todos. */
function Orders({ skin, links }: { skin: Skin; links: { key: string; from: Spot; to: Spot }[] }) {
  const color = `light-dark(${skin.trail[0]}, ${skin.trail[1]})`;
  return (
    <svg aria-hidden className="pointer-events-none absolute inset-0 overflow-visible" width="1" height="1">
      {links.map(({ key, from, to }) => {
        const path = curve([from[0], from[1] - CHEST], [to[0], to[1] - CHEST], 46);
        return (
          <g key={key} data-order={key}>
            <path className="av-world-order av-world-order-edge" d={path} />
            <path className="av-world-order" style={{ stroke: color }} d={path} />
            <circle className="av-world-order-end" cx={to[0]} cy={to[1] - CHEST} r="6" style={{ fill: color }} />
          </g>
        );
      })}
    </svg>
  );
}

function Boat({ skin, helpers, at, onHelper }: { skin: Skin; helpers: LiveHelper[]; at: Spot; onHelper: (helper: LiveHelper) => void }) {
  const { t } = useTranslation();
  const boat = skin.pieces.boat;
  return (
    <div className="absolute" style={{ left: at[0] - boat.foot[0], top: at[1] - boat.foot[1], width: boat.width, height: boat.height }}>
      {helpers.slice(0, Math.min(SEATED, boat.seats.length)).map((helper, i) => {
        const hit = hitBox(skin, boat.seats[i]!, true);
        const label = t("live.world.helper", { name: helper.title ?? t("session.untitled") });
        return (
          <PlainButton key={helper.key} aria-label={label} title={label} onClick={() => onHelper(helper)} className="nodrag absolute cursor-pointer" style={hit.button}>
            <span className="pointer-events-none absolute" style={hit.figure}><WorldMascot skin={skin} agent={helper.agent} mood="working" small /></span>
          </PlainButton>
        );
      })}
      <PieceArt art={boat} className="relative" />
      {helpers.length > SEATED && <span className="bg-bg border-line absolute start-full top-0 rounded-pill border px-1.5 text-xs tabular-nums">+{count(helpers.length - SEATED)}</span>}
    </div>
  );
}

const DOT = { waiting: "blocked", stalled: "waiting", retry: "queued", running: "running", queued: "queued", done: "completed" } as const satisfies Record<PlotState, string>;

/** O que a placa diz embaixo do nome: primeiro o que espera o usuário, depois por que não anda, depois o que ele faz agora. */
function SignText({ plot }: { plot: WorldPlot }) {
  const { t } = useTranslation();
  if (plot.kind === "finished") return <>{t("live.world.finished", { count: plot.actors.length })}</>;
  if (plot.session) return <>{sessionNow(plot.session, t)}</>;
  const asking = plot.actors.find((actor) => actor.mood === "asking")?.task;
  if (asking) return <>{questionsForUser(asking)[0]?.asked.question ?? waitText(asking, t) ?? t("live.world.mood.asking")}</>;
  const quiet = plot.actors.find((actor) => actor.mood === "stalled")?.task;
  if (quiet) return <NowLine task={quiet} stalled lines />;
  const stuck = plot.actors.find((actor) => actor.mood === "retry")?.task;
  const text = stuck ? waitText(stuck, t) : null;
  if (text) return <>{text}</>;
  const busy = plot.actors.find((actor) => actor.task?.status === "running")?.task;
  if (busy) return <NowLine task={busy} lines />;
  return <>{(plot.actors[0]!.task && waitText(plot.actors[0]!.task, t)) ?? t("task.status.queued")}</>;
}

/** Por quanto tempo uma mensagem deixa o envelope à vista, e por quanto ele voa entre os dois. */
const MAIL_MS = 2 * 60_000;
const FLIGHT_MS = 20_000;

/**
 * A última mensagem da equipe: voa de quem mandou até quem recebe, se os dois estão à vista, e depois fica ao lado da ilha por um
 * tempo. A mesma consulta do Canvas, que o WebSocket relê quando a árvore muda.
 */
function Mail({ skin, root, spots, at }: { skin: Skin; root: string; spots: ReadonlyMap<string, Spot>; at: Spot }) {
  const now = useNow(5_000);
  const node: NodeRef = { kind: "task", id: root };
  const { data } = useQuery({ queryKey: [COMMS_KEY, "tree", nodeKey(node)], queryFn: () => api.commsTree(node), staleTime: Infinity, retry: false });
  const last = data?.messages.reduce<(typeof data.messages)[number] | null>((best, message) => message.sent_at != null && message.sent_at > (best?.sent_at ?? "") ? message : best, null);
  if (!last || now - Date.parse(last.sent_at!) >= MAIL_MS) return null;
  const art = skin.pieces.mail;
  const from = last.from && spots.get(nodeKey(last.from));
  const to = last.to && spots.get(nodeKey(last.to));
  if (!from || !to || from === to || now - Date.parse(last.sent_at!) >= FLIGHT_MS) return <PieceAt art={art} at={at} />;
  const path = curve([from[0], from[1] - 40], [to[0], to[1] - 40], 70);
  return <span key={last.id} data-flight className="av-world-flight pointer-events-none absolute top-0 left-0" style={{ offsetPath: `path("${path}")` } as CSSProperties}><PieceArt art={art} /></span>;
}

/** A equipe que acabou, indo embora de barco. */
function Farewell({ skin, actors, at }: { skin: Skin; actors: WorldActor[]; at: Spot }) {
  const boat = skin.pieces.boat;
  const { foot } = mascotBox(skin, true);
  return (
    <div aria-hidden className="av-world-farewell absolute" style={{ left: at[0] - boat.foot[0], top: at[1] - boat.foot[1], width: boat.width, height: boat.height }}>
      {actors.slice(0, boat.seats.length).map((actor, i) => (
        <span key={actor.key} className="absolute" style={{ left: boat.seats[i]![0] - foot[0], top: boat.seats[i]![1] - foot[1] }}>
          <WorldMascot skin={skin} agent={actor.agent} mood="done" small />
        </span>
      ))}
      <PieceArt art={boat} className="relative" />
    </div>
  );
}

export function Plot({ data: { skin, terrain, plot, phase, opened, onOpen, onHelper } }: NodeProps<PlotNode>) {
  const { corner, sky, dock, mail, flag } = terrain.places;
  const { pieces } = skin;
  const [pointed, setPointed] = useState<string | null>(null);
  const seen = (phase === "leaving" && plot.kind !== "finished" ? [] : plot.actors).slice(0, terrain.spots.length).map((actor, i) => ({ actor, at: terrain.spots[i]! }));
  const spots = new Map(seen.map(({ actor, at }) => [actor.key, at]));
  const names = new Map(plot.actors.map((actor) => [actor.key, actor.name]));
  const root = plot.actors[0]?.key;
  // Quem está ligado ao apontado: quem delegou a ele e quem ele delegou. Só há o que mostrar com mais de um.
  const links = pointed == null || plot.kind !== "team" ? [] : seen.flatMap(({ actor, at }) => {
    const from = actor.parent && spots.get(actor.parent);
    return from && (actor.key === pointed || actor.parent === pointed) ? [{ key: actor.key, from, to: at, parent: actor.parent! }] : [];
  });
  const linked = new Set(links.flatMap(({ key, parent }) => [key, parent]));
  return (
    <div className="relative" data-phase={phase} style={{ width: terrain.width, height: terrain.height }}>
      <div className="av-world-land relative h-full">
      <PieceArt art={terrain} />
      {plot.kind === "session" && <PieceAt art={pieces.tent} at={corner} />}
      {plot.kind === "finished" && <><PieceAt art={pieces.flag} at={flag} /><PieceAt art={pieces.crates} at={corner} /></>}
      {/* Do fundo para a frente: quem pisa mais embaixo cobre quem está atrás. */}
      {[...seen].sort((a, b) => a.at[1] - b.at[1]).map(({ actor, at }) => (
        <Actor
          key={actor.key} skin={skin} actor={actor} at={at} selected={opened === actor.open.id} onOpen={onOpen} onPoint={setPointed}
          faded={links.length > 0 && !linked.has(actor.key)} from={actor.parent && actor.parent !== root ? names.get(actor.parent) ?? null : null}
        />
      ))}
      <Orders skin={skin} links={links} />
      </div>
      {phase === "leaving" && plot.kind !== "finished" && <Farewell skin={skin} actors={plot.actors} at={dock} />}
      {phase !== "leaving" && plot.kind === "team" && plot.actors.length > 1 && <Mail skin={skin} root={plot.actors[0]!.open.id} spots={spots} at={mail} />}
      {phase !== "leaving" && plot.state === "retry" && <PieceAt art={pieces.cloud} at={sky} />}
      {phase !== "leaving" && plot.helpers.length > 0 && <Boat skin={skin} helpers={plot.helpers} at={dock} onHelper={onHelper} />}
    </div>
  );
}

export function Sign({ data: { plot, phase, project, hidden } }: NodeProps<SignNode>) {
  const { t } = useTranslation();
  const title = plot.kind === "finished" ? t("live.board.finished") : plot.title || t("session.untitled");
  return (
    <section
      aria-label={title} data-state={plot.state} data-phase={phase}
      className={cx("av-world-sign bg-bg flex w-60 origin-top flex-col gap-0.5 rounded-lg border px-3 py-1.5", plot.state === "waiting" ? "border-waiting ring-waiting/40 ring-2" : plot.state === "stalled" ? "border-waiting" : "border-line")}
    >
      {project && <span className="text-muted-fg truncate text-[11px] leading-none" title={project}>{project}</span>}
      <span className="flex min-w-0 items-center gap-2 text-sm font-semibold">
        <StatusDot status={DOT[plot.state]} />
        <span className="min-w-0 truncate" title={title}>{title}</span>
        {hidden > 0 && <span className="text-muted-fg ms-auto shrink-0 text-xs font-normal tabular-nums" title={t("live.world.more", { count: hidden })}>+{count(hidden)}</span>}
      </span>
      <span className={cx("line-clamp-2 min-w-0 text-xs", plot.state === "waiting" ? "text-waiting" : "text-muted-fg")}><SignText plot={plot} /></span>
    </section>
  );
}
