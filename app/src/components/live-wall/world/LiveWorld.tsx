// O palco do Mundo: põe os terrenos do Ao vivo num espaço que se arrasta e aproxima, com a arte do pacote escolhido. Nada aqui
// conhece um pacote pelo nome.
import { useEffect, useId, useMemo, useRef, useState, type CSSProperties, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Panel, ReactFlow, ReactFlowProvider, useReactFlow, useViewportStore, ViewportPortal, type OnNodesChange } from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { LayoutGridIcon, MinusIcon, PlusIcon, ScanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { Service } from "@/api";
import { needsUser } from "@/components/WaitReason";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { usePresence } from "@/hooks/use-presence";
import { useProjects } from "@/lib/daemon";
import { beamPath, bestView, landsOf, liveWorld, worldLayout, type Box, type WorldPlot } from "@/lib/live-world";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { projectOf } from "@/lib/projects";
import { inLand, skinName, skinOf, SKINS, terrainFor, type Skin, type Terrain } from "@/lib/skins";
import type { LiveCanvasProps } from "../LiveCanvas";
import { Home, HomeSigns, Plot, Sign, SIGN_GROWS, SIGN_HEIGHT, SIGN_LIFT, type HomeNode, type HomeSignsNode, type PlotNode, type SignNode } from "./WorldNodes";

const HOME = "home";
const SIGN_OF = "sign:";
const nodeTypes = { home: Home, homeSigns: HomeSigns, plot: Plot, sign: Sign };
type WorldNode = HomeNode | HomeSignsNode | PlotNode | SignNode;
/** Acima da luz do farol, que passa por cima dos terrenos (`.av-world-beam`). */
const ABOVE_LIGHT = 1001;
const GAP = { x: 36, y: 28 };
/** O que fica livre em volta: dos lados, o barco e o envelope, que passam da borda do terreno; embaixo, os botões. */
const MARGIN = { side: 52, top: 24, bottom: 60 };

/** Diz ao CSS a que distância se olha. Direto no elemento, para o zoom não redesenhar os terrenos. */
function Distance({ root }: { root: RefObject<HTMLDivElement | null> }) {
  const zoom = useViewportStore((state) => Math.round(state.transform[2] * 20) / 20);
  useEffect(() => {
    root.current?.style.setProperty("--av-sign", `${Math.min(SIGN_GROWS, Math.max(1, 1 / zoom))}`);
    root.current?.toggleAttribute("data-close", zoom > 1);
  }, [root, zoom]);
  return null;
}

/** O mar embaixo de tudo: um ladrilho que anda e cresce com o mapa. Separado para que só ele se redesenhe ao arrastar. */
function Water({ skin }: { skin: Skin }) {
  const [x, y, zoom] = useViewportStore((state) => state.transform);
  const { water, sea } = skin;
  return (
    <div
      aria-hidden data-dense={water?.dense || undefined} data-pixelated={water?.pixelated || undefined} className="av-world-water absolute inset-0"
      style={{
        backgroundColor: `light-dark(${sea[0]}, ${sea[1]})`,
        ...(water && {
          "--art": `url("${water.url}")`, "--art-night": `url("${water.nightUrl ?? water.url}")`,
          backgroundSize: `${water.width * zoom}px ${water.height * zoom}px`, backgroundPosition: `${x}px ${y}px`,
        }),
      } as CSSProperties}
    />
  );
}

/** Meia largura da poça de luz: cobre um mascote com folga. */
const LIGHT = 92;

/** A luz do farol sobre quem espera o usuário. Passa por cima de tudo, como luz, e não recebe clique. */
function Beam({ id, lamp, terrain, asking, at }: {
  id: string;
  lamp: { x: number; y: number };
  terrain: Terrain;
  /** O lugar de quem espera. */
  asking: number;
  at: { x: number; y: number };
}) {
  const name = useId();
  const spot = terrain.spots[asking] ?? terrain.spots[0]!;
  const pool = { x: at.x - terrain.width / 2 + spot[0], y: at.y + spot[1] - 14, rx: LIGHT, ry: LIGHT * 0.5 };
  const path = beamPath(lamp, pool);
  return (
    <svg aria-hidden data-beam={id} className="av-world-beam" width="1" height="1">
      <defs>
        <linearGradient id={`${name}-ray`} gradientUnits="userSpaceOnUse" x1={lamp.x} y1={lamp.y} x2={pool.x} y2={pool.y}>
          <stop offset="0" stopColor="#ffe9a3" stopOpacity=".85" /><stop offset=".25" stopColor="#ffe9a3" stopOpacity=".4" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </linearGradient>
        <radialGradient id={`${name}-pool`}>
          <stop offset="0" stopColor="#ffe9a3" stopOpacity=".55" /><stop offset=".6" stopColor="#ffe9a3" stopOpacity=".3" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={`${name}-lamp`}>
          <stop offset="0" stopColor="#fff6d0" stopOpacity=".95" /><stop offset="1" stopColor="#ffe9a3" stopOpacity="0" />
        </radialGradient>
      </defs>
      {path && <path d={path} fill={`url(#${name}-ray)`} />}
      <ellipse cx={pool.x} cy={pool.y} rx={pool.rx} ry={pool.ry} fill={`url(#${name}-pool)`} />
      <circle cx={lamp.x} cy={lamp.y} r="26" fill={`url(#${name}-lamp)`} />
    </svg>
  );
}

/** A mesma lista de antes enquanto o conteúdo for igual. */
function useSame(plots: WorldPlot[]): WorldPlot[] {
  const [last, setLast] = useState(plots);
  if (last === plots) return last;
  const same = last.length === plots.length && last.every((plot, i) => equal(plot, plots[i]!));
  if (!same) setLast(plots);
  return same ? last : plots;
}

const equal = (a: WorldPlot, b: WorldPlot) =>
  a.key === b.key && a.state === b.state && a.title === b.title && a.project === b.project && a.session === b.session
  && a.actors.length === b.actors.length && a.actors.every((actor, i) => actor.key === b.actors[i]!.key && actor.mood === b.actors[i]!.mood && actor.task === b.actors[i]!.task)
  && a.helpers.length === b.helpers.length && a.helpers.every((helper, i) => helper.key === b.helpers[i]!.key && helper.title === b.helpers[i]!.title);

function World({ teams, sessions, finished, helpers, opened, onOpen, onHelper, focus, panels, services, stalled }: Omit<LiveCanvasProps, "helperLink" | "covered"> & {
  services: Service[];
  /** Os painéis por cima do palco, em cima à esquerda. */
  panels: RefObject<HTMLElement | null>;
}) {
  const { t, i18n } = useTranslation();
  const flow = useReactFlow();
  const skin = skinOf(useUserSettings().liveSkin);
  const update = useUpdateUserSettings();
  // Quanto cada terreno foi arrastado do lugar dele. Vale para todo pacote: trocar a arte não desarruma.
  const [moved, setMoved] = usePersistentState<Record<string, { x: number; y: number }>>("av.live.world", {}, 300);

  const projects = useProjects().data;
  // As listas de fora mudam de identidade a cada desenho; o conteúdo, não.
  const now = liveWorld({ teams, sessions, finished, helpers, waits: needsUser, stalled, project: (dir) => projectOf(dir, projects ?? [])?.id ?? null });
  const shown = usePresence(useSame(now));
  const plots = useMemo(() => shown.map((entry) => entry.item), [shown]);
  const lands = useMemo(() => landsOf(projects ?? []), [projects]);
  // Quantos terrenos por fileira. Só muda com o que há para mostrar ou a pedido: abrir a conversa ao lado não troca ninguém de lugar.
  const [columns, setColumns] = useState(3);
  const place = useMemo(() => {
    const sized = plots.map((plot) => {
      const { width, height } = terrainFor(skin, plot.actors.length);
      return { key: plot.key, width, height: height + SIGN_HEIGHT };
    });
    return (perRow: number) => {
      const spots = worldLayout(sized, { top: skin.home.height, ...GAP }, perRow);
      spots.set(HOME, { x: 0, y: 0 });
      for (const [key, spot] of spots) spots.set(key, { x: spot.x + (moved[key]?.x ?? 0), y: spot.y + (moved[key]?.y ?? 0) });
      return spots;
    };
  }, [plots, skin, moved]);
  const at = useMemo(() => place(columns), [place, columns]);

  const home: HomeNode = {
    id: HOME, type: "home", position: at.get(HOME)!, data: { skin, services }, initialWidth: skin.home.width, initialHeight: skin.home.height, selectable: false,
  };
  const homeSigns: HomeSignsNode = { ...home, id: `${SIGN_OF}${HOME}`, type: "homeSigns", zIndex: ABOVE_LIGHT, draggable: false, style: { pointerEvents: "none" } };
  const nodes = shown.flatMap(({ item: plot, phase }): [PlotNode, SignNode] => {
    const terrain = inLand(terrainFor(skin, plot.actors.length), (plot.project && lands.get(plot.project)) || 0);
    const project = plot.project ? projects?.find((other) => other.id === plot.project)?.name ?? null : null;
    const spot = at.get(plot.key)!;
    return [
      {
        id: plot.key, type: "plot", position: spot, selectable: false, initialWidth: terrain.width, initialHeight: terrain.height,
        draggable: phase !== "leaving", data: { skin, terrain, plot, phase, opened: opened?.id ?? null, onOpen, onHelper },
      },
      {
        id: SIGN_OF + plot.key, type: "sign", position: { x: spot.x, y: spot.y + terrain.height - SIGN_LIFT }, selectable: false, zIndex: ABOVE_LIGHT,
        initialWidth: 240, initialHeight: SIGN_HEIGHT, draggable: phase !== "leaving", data: { plot, phase, project, hidden: plot.actors.length - terrain.spots.length },
      },
    ];
  });
  const world: WorldNode[] = [home, homeSigns, ...nodes];

  const move: OnNodesChange<WorldNode> = (changes) => {
    // O que saiu da tela não volta para o mesmo lugar: guardar a posição dele só faria a lista crescer.
    const next = Object.fromEntries(Object.entries(moved).filter(([key]) => at.has(key)));
    let any = false;
    for (const change of changes.getByType("position")) {
      // Arrastar a placa leva o terreno dela.
      const key = change.id.replace(SIGN_OF, "");
      const from = world.find((node) => node.id === change.id)?.position;
      if (!change.position || !from) continue;
      const old = next[key] ?? { x: 0, y: 0 };
      next[key] = { x: old.x + change.position.x - from.x, y: old.y + change.position.y - from.y };
      any = true;
    }
    if (any) setMoved(next);
  };

  useEffect(() => {
    const plot = focus && plots.find((other) => other.actors.some((actor) => actor.open.id === focus.id));
    const spot = plot && at.get(plot.key);
    if (spot) void flow.setCenter(spot.x, spot.y + 120, { zoom: 1, duration: 300 });
    // Só quando alguém pede: a posição muda enquanto se arrasta.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);
  // Quando a arrumação muda, os terrenos deslizam até o lugar novo; arrastar continua direto.
  const order = `${columns} ${plots.map((plot) => plot.key).join(" ")}`;
  const [settled, setSettled] = useState(order);
  useEffect(() => {
    if (order === settled) return;
    const timer = setTimeout(() => setSettled(order), 700);
    return () => clearTimeout(timer);
  }, [order, settled]);

  const root = useRef<HTMLDivElement>(null);
  const boxes = (perRow: number): Box[] => {
    const spots = place(perRow);
    const homeAt = spots.get(HOME)!;
    return [
      { x: homeAt.x - skin.home.width / 2, y: homeAt.y, width: skin.home.width, height: skin.home.height },
      ...plots.map((plot) => {
        const { width, height } = terrainFor(skin, plot.actors.length);
        const spot = spots.get(plot.key)!;
        return { x: spot.x - width / 2, y: spot.y, width, height: height + SIGN_HEIGHT };
      }),
    ];
  };
  const arrange = (duration: number) => {
    const stage = root.current?.getBoundingClientRect();
    const over = panels.current?.getBoundingClientRect();
    if (!stage) return;
    const free = { x: MARGIN.side, y: MARGIN.top, width: stage.width - 2 * MARGIN.side, height: stage.height - MARGIN.top - MARGIN.bottom };
    const near = 12;
    const cover = over && { x: over.x - stage.x, y: over.y - stage.y, width: over.width + near, height: over.height + near };
    const view = bestView(boxes, plots.length, free, cover ?? null);
    if (!view) return void flow.fitView({ duration, minZoom: 0.3, maxZoom: 1, padding: { left: "32px", right: "32px", top: "56px", bottom: "64px" } });
    setColumns(view.columns);
    void flow.setViewport({ x: view.x, y: view.y, zoom: view.zoom }, { duration });
  };
  const covers = plots.map((plot) => `${plot.key}/${terrainFor(skin, plot.actors.length).spots.length}`).join(" ");
  useEffect(() => {
    // Depois de os painéis terem a medida deles.
    const timer = setTimeout(() => arrange(300), 60);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [covers, skin, services.length > 0]);

  const start = at.get(HOME)!;
  const tower = skin.pieces.tower;
  const light = tower.light ?? tower.foot;
  const lamp = { x: start.x - skin.home.width / 2 + skin.home.places.tower[0] - tower.foot[0] + light[0], y: start.y + skin.home.places.tower[1] - tower.foot[1] + light[1] };
  const pair = ([day, night]: readonly [string, string]) => `light-dark(${day}, ${night})`;
  return (
    <div ref={root} data-settling={order !== settled || undefined} className="av-world relative h-full w-full">
    <Water skin={skin} />
    <ReactFlow
      style={{ colorScheme: "inherit", "--xy-background-color": "transparent" } as CSSProperties}
      data-skin={skin.id} nodes={world} edges={[]} nodeTypes={nodeTypes} onNodesChange={move} nodeOrigin={[0.5, 0]}
      minZoom={0.1} maxZoom={2} nodeDragThreshold={4} nodesConnectable={false} nodesFocusable={false} deleteKeyCode={null}
      aria-label={t("live.title")} proOptions={{ hideAttribution: true }}
    >
      <Distance root={root} />
      <ViewportPortal>
        <svg aria-hidden className="pointer-events-none absolute overflow-visible" style={{ zIndex: -1 }} width="1" height="1">
          {shown.filter(({ item, phase }) => item.kind !== "finished" && phase !== "leaving").map(({ item: plot }) => {
            // Quem terminou não segue ligado ao usuário.
            const to = at.get(plot.key)!;
            const from = start.y + skin.home.height * 0.8;
            return <path key={plot.key} className="av-world-trail" style={{ stroke: pair(skin.trail) }} d={`M${start.x} ${from}Q${to.x} ${from + 10} ${to.x} ${to.y + 70}`} />;
          })}
        </svg>
        {shown.filter(({ item, phase }) => item.state === "waiting" && phase !== "leaving").map(({ item: plot }) => (
          <Beam key={plot.key} id={plot.key} lamp={lamp} terrain={terrainFor(skin, plot.actors.length)} asking={plot.actors.findIndex((actor) => actor.mood === "asking")} at={at.get(plot.key)!} />
        ))}
      </ViewportPortal>
      <Panel position="bottom-left" className="flex gap-1">
        {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, () => arrange(300)]] as const).map(([key, Icon, act]) => (
          <Button key={key} aria-label={t(`workflows.editor.${key}`)} title={t(`workflows.editor.${key}`)} onClick={() => void act()}><Icon aria-hidden className="size-4" /></Button>
        ))}
        {Object.keys(moved).length > 0 && <Button onClick={() => setMoved({})} className="text-xs"><LayoutGridIcon aria-hidden className="size-4" /> {t("live.board.tidy")}</Button>}
      </Panel>
      {SKINS.length > 1 && (
        <Panel position="bottom-right">
          <SegmentedControl aria-label={t("settings.liveSkin")} value={skin.id} onValueChange={(id) => id && update({ liveSkin: id })} className="text-xs">
            <SegmentedControlIndicator />
            {SKINS.map((id) => <SegmentedControlItem key={id} value={id}>{skinName(id, i18n.language)}</SegmentedControlItem>)}
          </SegmentedControl>
        </Panel>
      )}
    </ReactFlow>
    </div>
  );
}

export default function LiveWorld(props: Parameters<typeof World>[0]) {
  return <ReactFlowProvider><World {...props} /></ReactFlowProvider>;
}
