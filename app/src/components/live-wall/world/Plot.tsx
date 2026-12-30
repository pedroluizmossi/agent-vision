// O terreno de uma equipe: junta a arte do pacote com quem está nele.
import { useState } from "react";
import type { NodeProps } from "@xyflow/react";
import { Actor } from "./Actor";
import { Boat, Farewell } from "./Boat";
import type { PlotNode } from "./nodes";
import { PieceArt, PieceAt } from "./PieceArt";
import { Mail, Orders, ordersOf } from "./Talk";

export function Plot({ data: { skin, terrain, plot, phase, opened, onOpen, onHelper } }: NodeProps<PlotNode>) {
  const { corner, sky, dock, mail, flag } = terrain.places;
  const { pieces } = skin;
  const [pointed, setPointed] = useState<string | null>(null);
  const seen = (phase === "leaving" && plot.kind !== "finished" ? [] : plot.actors).slice(0, terrain.spots.length).map((actor, i) => ({ actor, at: terrain.spots[i]! }));
  const spots = new Map(seen.map(({ actor, at }) => [actor.key, at]));
  const names = new Map(plot.actors.map((actor) => [actor.key, actor.name]));
  const root = plot.actors[0]?.key;
  const { links, linked } = ordersOf(pointed, seen);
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
      {phase !== "leaving" && plot.mail && plot.actors.length > 1 && <Mail skin={skin} mail={plot.mail} spots={spots} at={mail} />}
      {phase !== "leaving" && plot.state === "retry" && <PieceAt art={pieces.cloud} at={sky} />}
      {phase !== "leaving" && plot.helpers.length > 0 && <Boat skin={skin} helpers={plot.helpers} at={dock} onHelper={onHelper} />}
    </div>
  );
}
