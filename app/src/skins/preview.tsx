// A amostra dos pacotes visuais, em http://localhost:1420/skins.html com `pnpm dev`: todas as peças, os lugares de cada terreno e
// todos os gestos. É de quem monta um pacote e não entra no build do app.
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@/index.css";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { PieceArt, PieceAt } from "@/components/live-wall/world/PieceArt";
import { mascotBox, WorldMascot } from "@/components/live-wall/world/WorldMascot";
import { SkinCompanion } from "@/components/companion/SkinCompanion";
import type { CompanionMood } from "@/lib/companion";
import { MASCOTS } from "@/lib/user-settings";
import { useWorldMascots } from "@/lib/package-art";
import { PIECES, skinOf, SKINS, type Skin, type Spot } from "@/lib/skins";

const MOODS: CompanionMood[] = ["resting", "working", "thinking", "writing", "reading", "command", "asking", "background", "retry", "done", "failed", "stalled"];
const AGENTS = Object.keys(AGENT_LABEL) as AgentKind[];

const Mark = ({ at: [x, y], text }: { at: Spot; text: string }) => (
  <span className="absolute size-1.5 rounded-pill bg-red-600 text-[10px] leading-none whitespace-nowrap text-black" style={{ left: x - 3, top: y - 3 }}>
    <span className="absolute start-2 top-0 bg-white/80 px-0.5">{text}</span>
  </span>
);

function Preview({ skin }: { skin: Skin }) {
  const { foot } = mascotBox(skin.mascots);
  const mascot = useWorldMascots(skin);
  return (
    <div className="flex flex-wrap items-end gap-8 p-6">
      {[skin.home, ...skin.terrains].map((terrain, i) => (
        <figure key={i} className="relative" style={{ width: terrain.width, height: terrain.height }}>
          <PieceArt art={terrain} />
          {"spots" in terrain && terrain.spots.map((spot, n) => (
            <span key={n} className="absolute" style={{ left: spot[0] - foot[0], top: spot[1] - foot[1] }}><WorldMascot look={mascot(AGENTS[n % AGENTS.length]!, { id: `${n}` })} agent={AGENTS[n % AGENTS.length]!} mood="resting" /></span>
          ))}
          {"spots" in terrain
            ? terrain.spots.map((spot, n) => <Mark key={n} at={spot} text={`${n + 1}`} />)
            : <><PieceAt art={skin.pieces.house} at={skin.home.places.house} /><PieceAt art={skin.pieces.mill} at={skin.home.places.mill} /><PieceAt art={skin.pieces.tower} at={skin.home.places.tower} /></>}
          {Object.entries(terrain.places).map(([name, spot]) => <Mark key={name} at={spot} text={name} />)}
        </figure>
      ))}
      {PIECES.map((name) => <figure key={name}><PieceArt art={skin.pieces[name]} /><figcaption className="text-xs">{name}</figcaption></figure>)}
      <div className="grid basis-full gap-2" style={{ gridTemplateColumns: `repeat(${MOODS.length}, max-content)` }}>
        {MASCOTS.flatMap((mascot) => MOODS.map((mood) => (
          <figure key={mascot + mood} data-brand="anthropic"><SkinCompanion skin={skin.id} mascot={mascot} mood={mood} /><figcaption className="text-xs">{mood}</figcaption></figure>
        )))}
      </div>
    </div>
  );
}

const sea = ({ sea, water }: Skin, night: boolean) => ({
  backgroundColor: sea[night ? 1 : 0], ...(water && { backgroundImage: `url("${(night && water.nightUrl) || water.url}")`, backgroundSize: `${water.width}px ${water.height}px` }),
});

function App() {
  const [night, setNight] = useState(false);
  useEffect(() => void (document.documentElement.dataset.avTheme = night ? "dark" : "light"), [night]);
  return (
    <>
      <label className="fixed end-3 top-3 z-10 text-sm"><input type="checkbox" checked={night} onChange={(e) => setNight(e.target.checked)} /> noite</label>
      {SKINS.map((id) => <section key={id} style={sea(skinOf(id), night)}><h2 className="p-4 pb-0 text-lg font-semibold">{id}</h2><Preview skin={skinOf(id)} /></section>)}
    </>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
