import type { AgentKind } from "@/api";
import { Companion } from "@/components/companion/Companion";
import { onSheet, SheetMascot } from "@/components/companion/SheetMascot";
import { AGENT_BRAND } from "@/lib/brands";
import type { CompanionMood } from "@/lib/companion";
import { moodOn, useNeedArt, type MascotLook } from "@/lib/package-art";
import { isPackageItem } from "@/lib/package-id";
import type { MascotSheet, Spot } from "@/lib/skins";

/** A altura de um mascote em SVG no terreno; o da folha tem a do próprio desenho. */
const VECTOR = 112;
const SMALL = 0.45;

/** O tamanho e o pé do mascote no terreno, pela folha de onde ele sai. */
export function mascotBox(sheet: MascotSheet | null, small = false) {
  const full = sheet ? { width: sheet.width, height: sheet.height, foot: sheet.foot } : { width: (VECTOR * 110) / 90, height: VECTOR, foot: [(VECTOR * 44) / 90, (VECTOR * 88) / 90] as const };
  const zoom = small ? SMALL : 1;
  return { width: full.width * zoom, height: full.height * zoom, foot: [full.foot[0] * zoom, full.foot[1] * zoom] as const };
}

/** Um mascote no Mundo: o da folha, ou o companheiro em SVG se ela não o traz. */
export function WorldMascot({ look, agent, mood, small = false }: { look: MascotLook; agent: AgentKind; mood: CompanionMood; small?: boolean }) {
  const { mascot, sheet, pending } = look;
  // Um sorteado pode não estar em nenhuma outra preferência: as imagens dele chegam quando ele aparece.
  useNeedArt(mascot);
  const shown = moodOn(look, mood);
  if (onSheet(sheet, mascot, shown)) return <SheetMascot sheet={sheet} mascot={mascot} mood={shown} zoom={small ? SMALL : 1} />;
  if (pending || isPackageItem(mascot)) return null;
  const { width, height } = mascotBox(sheet, small);
  return (
    <span aria-hidden data-brand={AGENT_BRAND[agent]} className="av-vector block" style={{ width, height }}>
      <Companion mascot={mascot} mood={mood} />
    </span>
  );
}

/** O corpo, de pé no lugar dele. A figura tem margem para o que ele segura, e numa ilha cheia ela tomaria o clique do vizinho. */
const BODY = { width: 60, height: 98 };

/** Onde fica o botão de um mascote, do tamanho do corpo, e onde a figura inteira cai dentro dele. */
export function hitBox(sheet: MascotSheet | null, [x, y]: Spot, small = false) {
  const zoom = small ? 0.45 : 1;
  const [width, height] = [BODY.width * zoom, BODY.height * zoom];
  const { foot } = mascotBox(sheet, small);
  return {
    button: { left: x - width / 2, top: y - height, width, height },
    figure: { left: width / 2 - foot[0], top: height - foot[1] },
  };
}
