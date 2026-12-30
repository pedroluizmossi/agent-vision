// O palco do Mundo: põe os terrenos do Ao vivo num espaço que se arrasta e aproxima, com a arte do pacote escolhido. Nada aqui
// conhece um pacote pelo nome.
import { useEffect, useId, useMemo, useRef, type CSSProperties, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Panel, ReactFlow, ReactFlowProvider, useReactFlow, useViewportStore, ViewportPortal, type OnNodesChange } from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { LayoutGridIcon, MinusIcon, PlusIcon, ScanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { Service } from "@/api";
import { needsUser } from "@/components/WaitReason";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { beamPath, liveWorld, worldLayout } from "@/lib/live-world";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { skinName, skinOf, SKINS, terrainFor, type Terrain } from "@/lib/skins";
import type { LiveCanvasProps } from "../LiveCanvas";
import { Home, Plot, SIGN_GROWS, SIGN_HEIGHT, type HomeNode, type PlotNode } from "./WorldNodes";

const HOME = "home";
const nodeTypes = { home: Home, plot: Plot };
const FIT = { minZoom: 0.45, maxZoom: 1 } as const;
const PADDING = { top: "56px", right: "32px", bottom: "64px" } as const;
const GAP = { x: 36, y: 56 };

/** Diz ao CSS a que distância se olha. Direto no elemento, para o zoom não redesenhar os terrenos. */
function Distance({ root }: { root: RefObject<HTMLDivElement | null> }) {
  const zoom = useViewportStore((state) => Math.round(state.transform[2] * 20) / 20);
  useEffect(() => {
    root.current?.style.setProperty("--av-sign", `${Math.min(SIGN_GROWS, Math.max(1, 1 / zoom))}`);
    root.current?.toggleAttribute("data-close", zoom > 1);
  }, [root, zoom]);
  return null;
}

/** A luz do farol sobre quem espera o usuário. Passa por cima de tudo, como luz, e não recebe clique. */
function Beam({ id, lamp, terrain, at }: { id: string; lamp: { x: number; y: number }; terrain: Terrain; at: { x: number; y: number } }) {
  const name = useId();
  const middle = (axis: 0 | 1) => terrain.spots.reduce((sum, spot) => sum + spot[axis], 0) / terrain.spots.length;
  const pool = { x: at.x - terrain.width / 2 + middle(0), y: at.y + middle(1), rx: terrain.width * 0.34, ry: terrain.width * 0.16 };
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

function World({ teams, sessions, finished, helpers, opened, onOpen, onHelper, focus, covered, services }: Omit<LiveCanvasProps, "helperLink" | "stalled"> & { services: Service[] }) {
  const { t, i18n } = useTranslation();
  const flow = useReactFlow();
  const skin = skinOf(useUserSettings().liveSkin);
  const update = useUpdateUserSettings();
  // Quanto cada terreno foi arrastado do lugar dele. Vale para todo pacote: trocar a arte não desarruma.
  const [moved, setMoved] = usePersistentState<Record<string, { x: number; y: number }>>("av.live.world", {}, 300);

  const plots = useMemo(() => liveWorld({ teams, sessions, finished, helpers, waits: needsUser }), [teams, sessions, finished, helpers]);
  const at = useMemo(() => {
    // A medida sai dos terrenos em uso: com equipes pequenas, tudo fica mais perto e maior na tela.
    const used = plots.map((plot) => terrainFor(skin, plot.actors.length));
    const width = Math.max(0, ...used.map((terrain) => terrain.width));
    const height = Math.max(0, ...used.map((terrain) => terrain.height));
    const spots = worldLayout(plots.map((plot) => plot.key), { width: width + GAP.x, height: height + SIGN_HEIGHT + GAP.y, top: skin.home.height });
    spots.set(HOME, { x: 0, y: 0 });
    for (const [key, spot] of spots) spots.set(key, { x: spot.x + (moved[key]?.x ?? 0), y: spot.y + (moved[key]?.y ?? 0) });
    return spots;
  }, [plots, skin, moved]);

  const home: HomeNode = {
    id: HOME, type: "home", position: at.get(HOME)!, data: { skin, services }, initialWidth: skin.home.width, initialHeight: skin.home.height, selectable: false,
  };
  const nodes = plots.map((plot): PlotNode => {
    const terrain = terrainFor(skin, plot.actors.length);
    return {
      id: plot.key, type: "plot", position: at.get(plot.key)!, selectable: false, initialWidth: terrain.width, initialHeight: terrain.height + SIGN_HEIGHT,
      data: { skin, terrain, plot, opened: opened?.id ?? null, onOpen, onHelper },
    };
  });

  const move: OnNodesChange<HomeNode | PlotNode> = (changes) => {
    // O que saiu da tela não volta para o mesmo lugar: guardar a posição dele só faria a lista crescer.
    const next = Object.fromEntries(Object.entries(moved).filter(([key]) => at.has(key)));
    let any = false;
    for (const change of changes.getByType("position")) {
      const from = at.get(change.id);
      if (!change.position || !from) continue;
      const old = next[change.id] ?? { x: 0, y: 0 };
      next[change.id] = { x: old.x + change.position.x - from.x, y: old.y + change.position.y - from.y };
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
  const fit = { ...FIT, padding: { ...PADDING, left: covered ? "430px" : "32px" } } as const;
  const covers = [HOME, ...plots.map((plot) => plot.key)].join(" ");
  useEffect(() => {
    // Terreno novo, ou arte de outro tamanho: a vista se ajusta depois de os terrenos terem medida.
    const timer = setTimeout(() => void flow.fitView({ ...fit, duration: 300 }), 60);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [flow, covers, skin, covered]);

  const root = useRef<HTMLDivElement>(null);
  const start = at.get(HOME)!;
  const tower = skin.pieces.tower;
  const light = tower.light ?? tower.foot;
  const lamp = { x: start.x - skin.home.width / 2 + skin.home.places.tower[0] - tower.foot[0] + light[0], y: start.y + skin.home.places.tower[1] - tower.foot[1] + light[1] };
  const pair = ([day, night]: readonly [string, string]) => `light-dark(${day}, ${night})`;
  return (
    <div ref={root} className="h-full w-full">
    <ReactFlow
      style={{ colorScheme: "inherit", "--xy-background-color": "transparent", background: pair(skin.sea) } as CSSProperties}
      data-skin={skin.id} nodes={[home, ...nodes]} edges={[]} nodeTypes={nodeTypes} onNodesChange={move} nodeOrigin={[0.5, 0]}
      fitView fitViewOptions={fit} minZoom={0.1} maxZoom={2} nodeDragThreshold={4} nodesConnectable={false} nodesFocusable={false} deleteKeyCode={null}
      aria-label={t("live.title")} proOptions={{ hideAttribution: true }}
    >
      <Distance root={root} />
      <ViewportPortal>
        <svg aria-hidden className="pointer-events-none absolute overflow-visible" style={{ zIndex: -1 }} width="1" height="1">
          {plots.filter((plot) => plot.kind !== "finished").map((plot) => {
            // Quem terminou não segue ligado ao usuário.
            const to = at.get(plot.key)!;
            const from = start.y + skin.home.height * 0.8;
            return <path key={plot.key} className="av-world-trail" style={{ stroke: pair(skin.trail) }} d={`M${start.x} ${from}Q${to.x} ${from + 10} ${to.x} ${to.y + 70}`} />;
          })}
        </svg>
        {plots.filter((plot) => plot.state === "waiting").map((plot) => (
          <Beam key={plot.key} id={plot.key} lamp={lamp} terrain={terrainFor(skin, plot.actors.length)} at={at.get(plot.key)!} />
        ))}
      </ViewportPortal>
      <Panel position="bottom-left" className="flex gap-1">
        {([["zoomOut", MinusIcon, () => flow.zoomOut()], ["zoomIn", PlusIcon, () => flow.zoomIn()], ["fit", ScanIcon, () => flow.fitView({ ...fit, duration: 300 })]] as const).map(([key, Icon, act]) => (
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
