// O barco: os subagentes que chegaram e a equipe que vai embora.
import { useTranslation } from "react-i18next";
import { PlainButton } from "@/components/PlainButton";
import { count } from "@/lib/format";
import type { LiveHelper } from "@/lib/live-board";
import type { WorldActor } from "@/lib/live-world";
import type { Skin, Spot } from "@/lib/skins";
import { PieceArt } from "./PieceArt";
import { useWorldMascots } from "@/lib/package-art";
import { hitBox, mascotBox, WorldMascot } from "./WorldMascot";

/** Quantos subagentes cabem à vista no barco. */
const SEATED = 2;

export function Boat({ skin, helpers, at, onHelper }: { skin: Skin; helpers: LiveHelper[]; at: Spot; onHelper: (helper: LiveHelper) => void }) {
  const { t } = useTranslation();
  const boat = skin.pieces.boat;
  const mascot = useWorldMascots(skin);
  return (
    <div className="absolute" style={{ left: at[0] - boat.foot[0], top: at[1] - boat.foot[1], width: boat.width, height: boat.height }}>
      {helpers.slice(0, Math.min(SEATED, boat.seats.length)).map((helper, i) => {
        const look = mascot(helper.agent, { id: helper.key });
        const hit = hitBox(look.sheet, boat.seats[i]!, true);
        const label = t("live.world.helper", { name: helper.title ?? t("session.untitled") });
        return (
          <PlainButton key={helper.key} aria-label={label} title={label} onClick={() => onHelper(helper)} className="nodrag absolute cursor-pointer" style={hit.button}>
            <span className="pointer-events-none absolute" style={hit.figure}><WorldMascot look={look} agent={helper.agent} mood="working" small /></span>
          </PlainButton>
        );
      })}
      <PieceArt art={boat} className="relative" />
      {helpers.length > SEATED && <span className="bg-bg border-line absolute start-full top-0 rounded-pill border px-1.5 text-xs tabular-nums">+{count(helpers.length - SEATED)}</span>}
    </div>
  );
}

/** A equipe que acabou, indo embora de barco. */
export function Farewell({ skin, actors, at }: { skin: Skin; actors: WorldActor[]; at: Spot }) {
  const boat = skin.pieces.boat;
  const mascot = useWorldMascots(skin);
  return (
    <div aria-hidden className="av-world-farewell absolute" style={{ left: at[0] - boat.foot[0], top: at[1] - boat.foot[1], width: boat.width, height: boat.height }}>
      {actors.slice(0, boat.seats.length).map((actor, i) => {
        const look = mascot(actor.agent, { id: actor.open.id, turn: actor.task?.started_at });
        const { foot } = mascotBox(look.sheet, true);
        return (
          <span key={actor.key} className="absolute" style={{ left: boat.seats[i]![0] - foot[0], top: boat.seats[i]![1] - foot[1] }}>
            <WorldMascot look={look} agent={actor.agent} mood="done" small />
          </span>
        );
      })}
      <PieceArt art={boat} className="relative" />
    </div>
  );
}
