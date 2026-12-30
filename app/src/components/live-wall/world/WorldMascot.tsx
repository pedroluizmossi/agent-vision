import type { AgentKind } from "@/api";
import { Companion } from "@/components/companion/Companion";
import { onSheet, SheetMascot } from "@/components/companion/SheetMascot";
import { AGENT_BRAND } from "@/lib/brands";
import { mascotOf, type CompanionMood } from "@/lib/companion";
import { useUserSettings } from "@/lib/settings-context";
import type { Skin, Spot } from "@/lib/skins";

/** A altura de um mascote em SVG no terreno; o da folha tem a do próprio desenho. */
const VECTOR = 112;
const SMALL = 0.45;

/** O tamanho e o pé do mascote no pacote. */
export function mascotBox({ mascots }: Skin, small = false) {
  const full = mascots ? { width: mascots.width, height: mascots.height, foot: mascots.foot } : { width: (VECTOR * 110) / 90, height: VECTOR, foot: [(VECTOR * 44) / 90, (VECTOR * 88) / 90] as const };
  const zoom = small ? SMALL : 1;
  return { width: full.width * zoom, height: full.height * zoom, foot: [full.foot[0] * zoom, full.foot[1] * zoom] as const };
}

/** Um mascote no Mundo: o da folha do pacote, ou o companheiro em SVG se o pacote não traz a dele. */
export function WorldMascot({ skin, agent, mood, small = false }: { skin: Skin; agent: AgentKind; mood: CompanionMood; small?: boolean }) {
  const { companion, cliMascots } = useUserSettings();
  const mascot = mascotOf(companion === "off" ? "cli" : companion, agent, cliMascots);
  if (onSheet(skin.mascots, mascot, mood)) return <SheetMascot sheet={skin.mascots} mascot={mascot} mood={mood} zoom={small ? SMALL : 1} />;
  const { width, height } = mascotBox(skin, small);
  return (
    <span aria-hidden data-brand={AGENT_BRAND[agent]} className="av-vector block" style={{ width, height }}>
      <Companion mascot={mascot} mood={mood} />
    </span>
  );
}

/** O corpo, de pé no lugar dele. A figura tem margem para o que ele segura, e numa ilha cheia ela tomaria o clique do vizinho. */
const BODY = { width: 60, height: 98 };

/** Onde fica o botão de um mascote, do tamanho do corpo, e onde a figura inteira cai dentro dele. */
export function hitBox(skin: Skin, [x, y]: Spot, small = false) {
  const zoom = small ? 0.45 : 1;
  const [width, height] = [BODY.width * zoom, BODY.height * zoom];
  const { foot } = mascotBox(skin, small);
  return {
    button: { left: x - width / 2, top: y - height, width, height },
    figure: { left: width / 2 - foot[0], top: height - foot[1] },
  };
}
