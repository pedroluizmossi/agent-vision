// Os terrenos do Mundo: o do usuário e o de cada equipe. A arte vem do pacote; textos, botões e estado são daqui.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Node, NodeProps } from "@xyflow/react";
import { useQuery } from "@tanstack/react-query";
import { AGENT_SHORT_LABEL, api, type NodeRef, type Service } from "@/api";
import { NowLine } from "@/components/NowLine";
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
import type { PlotState, WorldActor, WorldPlot } from "@/lib/live-world";
import type { Skin, Spot, Terrain } from "@/lib/skins";
import { sessionNow } from "../session-now";
import { PieceArt, PieceAt } from "./PieceArt";
import { mascotBox, WorldMascot } from "./WorldMascot";

/** A placa cresce até tantas vezes para continuar legível de longe. */
export const SIGN_GROWS = 1.6;
const SIGN = 50;
/** O espaço dela embaixo do terreno. */
export const SIGN_HEIGHT = SIGN * SIGN_GROWS;
/** Quantos subagentes cabem à vista no barco. */
const SEATED = 2;

export type HomeNode = Node<{ skin: Skin; services: Service[] }, "home">;
export type PlotNode = Node<{
  skin: Skin;
  terrain: Terrain;
  plot: WorldPlot;
  opened: string | null;
  onOpen: (opened: WorldActor["open"]) => void;
  onHelper: (helper: LiveHelper) => void;
}, "plot">;

const Tag = ({ children, at: [x, y] }: { children: ReactNode; at: Spot }) => (
  <span className="av-world-sign bg-bg border-line absolute max-w-44 origin-top -translate-x-1/2 truncate rounded-pill border px-2.5 py-0.5 text-xs" style={{ left: x, top: y + 6 }}>{children}</span>
);

export function Home({ data: { skin, services } }: NodeProps<HomeNode>) {
  const { t } = useTranslation();
  const { home, pieces } = skin;
  const { house, tower, mill } = home.places;
  return (
    <div className="relative" style={{ width: home.width, height: home.height }}>
      <PieceArt art={home} />
      <PieceAt art={pieces.house} at={house} />
      {services.length > 0 && <PieceAt art={pieces.mill} at={mill} />}
      <PieceAt art={pieces.tower} at={tower} />
      <Tag at={house}><span className="font-medium">{t("live.world.you")}</span></Tag>
      {services.length > 0 && (
        <Tag at={mill}>{services.length === 1 ? [services[0]!.name, services[0]!.port].filter(Boolean).join(" · ") : t("live.world.services", { count: services.length })}</Tag>
      )}
    </div>
  );
}

function Actor({ skin, actor, at, selected, onOpen }: { skin: Skin; actor: WorldActor; at: Spot; selected: boolean; onOpen: (open: WorldActor["open"]) => void }) {
  const { t } = useTranslation();
  // A mesma consulta dos cartões do Canvas: o WebSocket a mantém em dia.
  const events = useTaskActivity(actor.task?.id ?? "", actor.mood == null && actor.task != null).data;
  const mood: CompanionMood = actor.mood ?? activityMood(events);
  const { foot } = mascotBox(skin);
  const name = actor.name || t("session.untitled");
  const label = `${name} · ${AGENT_SHORT_LABEL[actor.agent]} · ${t(`live.world.mood.${mood}`)}`;
  return (
    <PlainButton
      aria-label={label} title={label} aria-pressed={selected} data-mood={mood}
      onClick={() => onOpen(actor.open)}
      className={cx("nodrag absolute cursor-pointer rounded-md", selected && "ring-primary ring-2")}
      style={{ left: at[0] - foot[0], top: at[1] - foot[1] }}
    >
      <WorldMascot skin={skin} agent={actor.agent} mood={mood} />
    </PlainButton>
  );
}

function Boat({ skin, helpers, at, onHelper }: { skin: Skin; helpers: LiveHelper[]; at: Spot; onHelper: (helper: LiveHelper) => void }) {
  const { t } = useTranslation();
  const boat = skin.pieces.boat;
  const { foot } = mascotBox(skin, true);
  return (
    <div className="absolute" style={{ left: at[0] - boat.foot[0], top: at[1] - boat.foot[1], width: boat.width, height: boat.height }}>
      {helpers.slice(0, Math.min(SEATED, boat.seats.length)).map((helper, i) => {
        const [x, y] = boat.seats[i]!;
        const label = t("live.world.helper", { name: helper.title ?? t("session.untitled") });
        return (
          <PlainButton key={helper.key} aria-label={label} title={label} onClick={() => onHelper(helper)} className="nodrag absolute cursor-pointer" style={{ left: x - foot[0], top: y - foot[1] }}>
            <WorldMascot skin={skin} agent={helper.agent} mood="working" small />
          </PlainButton>
        );
      })}
      <PieceArt art={boat} className="relative" />
      {helpers.length > SEATED && <span className="bg-bg border-line absolute start-full top-0 rounded-pill border px-1.5 text-xs tabular-nums">+{count(helpers.length - SEATED)}</span>}
    </div>
  );
}

const DOT = { waiting: "blocked", retry: "queued", running: "running", queued: "queued", done: "completed" } as const satisfies Record<PlotState, string>;

/** O que a placa diz embaixo do nome: primeiro o que espera o usuário, depois por que não anda, depois o que ele faz agora. */
function SignText({ plot }: { plot: WorldPlot }) {
  const { t } = useTranslation();
  if (plot.kind === "finished") return <>{t("live.world.finished", { count: plot.actors.length })}</>;
  if (plot.session) return <>{sessionNow(plot.session, t)}</>;
  const asking = plot.actors.find((actor) => actor.mood === "asking")?.task;
  if (asking) return <>{questionsForUser(asking)[0]?.asked.question ?? waitText(asking, t) ?? t("live.world.mood.asking")}</>;
  const stuck = plot.actors.find((actor) => actor.mood === "retry")?.task;
  const text = stuck ? waitText(stuck, t) : null;
  if (text) return <>{text}</>;
  const busy = plot.actors.find((actor) => actor.task?.status === "running")?.task;
  if (busy) return <NowLine task={busy} />;
  return <>{(plot.actors[0]!.task && waitText(plot.actors[0]!.task, t)) ?? t("task.status.queued")}</>;
}

/** Por quanto tempo uma mensagem deixa o envelope à vista. */
const MAIL_MS = 2 * 60_000;

/** O envelope: alguém da equipe mandou mensagem há pouco. A mesma consulta do Canvas, que o WebSocket relê quando a árvore muda. */
function Mail({ skin, root, at }: { skin: Skin; root: string; at: Spot }) {
  const now = useNow(10_000);
  const node: NodeRef = { kind: "task", id: root };
  const { data } = useQuery({ queryKey: [COMMS_KEY, "tree", nodeKey(node)], queryFn: () => api.commsTree(node), staleTime: Infinity, retry: false });
  const recent = data?.messages.some((message) => message.sent_at != null && now - Date.parse(message.sent_at) < MAIL_MS);
  return recent ? <PieceAt art={skin.pieces.mail} at={at} /> : null;
}

export function Plot({ data: { skin, terrain, plot, opened, onOpen, onHelper } }: NodeProps<PlotNode>) {
  const { t } = useTranslation();
  const { corner, sky, dock } = terrain.places;
  const { pieces } = skin;
  const more = plot.actors.length - terrain.spots.length;
  const title = plot.kind === "finished" ? t("live.board.finished") : plot.title || t("session.untitled");
  return (
    <section aria-label={title} data-state={plot.state} className="relative" style={{ width: terrain.width }}>
      <div className="relative" style={{ height: terrain.height }}>
        <PieceArt art={terrain} />
        {plot.kind === "session" && <PieceAt art={pieces.tent} at={corner} />}
        {plot.kind === "finished" && <><PieceAt art={pieces.flag} at={terrain.places.flag} /><PieceAt art={pieces.crates} at={corner} /></>}
        {/* Do fundo para a frente: quem pisa mais embaixo cobre quem está atrás. */}
        {plot.actors.slice(0, terrain.spots.length).map((actor, i) => ({ actor, at: terrain.spots[i]! })).sort((a, b) => a.at[1] - b.at[1]).map(({ actor, at }) => (
          <Actor key={actor.key} skin={skin} actor={actor} at={at} selected={opened === actor.open.id} onOpen={onOpen} />
        ))}
        {plot.kind === "team" && plot.actors.length > 1 && <Mail skin={skin} root={plot.actors[0]!.open.id} at={terrain.places.mail} />}
        {plot.state === "retry" && <PieceAt art={pieces.cloud} at={sky} />}
        {plot.helpers.length > 0 && <Boat skin={skin} helpers={plot.helpers} at={dock} onHelper={onHelper} />}
      </div>
      <div
        className={cx("av-world-sign bg-bg mx-auto flex w-56 origin-top flex-col gap-0.5 rounded-lg border px-3 py-1.5", plot.state === "waiting" ? "border-waiting ring-waiting/40 ring-2" : "border-line")}
        style={{ height: SIGN, marginTop: -8 }}
      >
        <span className="flex min-w-0 items-center gap-2 text-sm font-semibold">
          <StatusDot status={DOT[plot.state]} />
          <span className="min-w-0 truncate" title={title}>{title}</span>
          {more > 0 && <span className="text-muted-fg ms-auto shrink-0 text-xs font-normal tabular-nums" title={t("live.world.more", { count: more })}>+{count(more)}</span>}
        </span>
        <span className={cx("block min-w-0 truncate text-xs", plot.state === "waiting" ? "text-waiting" : "text-muted-fg")}><SignText plot={plot} /></span>
      </div>
    </section>
  );
}
