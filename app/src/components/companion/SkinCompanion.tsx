import type { CompanionMood } from "@/lib/companion";
import { skinOf } from "@/lib/skins";
import type { Mascot } from "@/lib/user-settings";
import { Companion } from "./Companion";
import { onSheet, SheetMascot } from "./SheetMascot";

/** A altura, em pontos da arte, entre o pé e o alto do que ele mostra: o balão de quem pensa ou pergunta. */
const STAGE = { full: 60, small: 28 };

/** O companheiro fora do Mundo, no mesmo visual dele: com a folha do pacote, se ela existe, ou em SVG. */
export function SkinCompanion({ skin, mascot, mood, small = false }: { skin: string; mascot: Mascot; mood: CompanionMood; small?: boolean }) {
  const sheet = skinOf(skin).mascots;
  if (!onSheet(sheet, mascot, mood)) return <Companion mascot={mascot} mood={mood} small={small} />;
  // Um pixel da arte por pixel da tela, ou metade disso nos pequenos.
  const zoom = (small ? 0.5 : 1) / sheet.scale;
  const [footX, footY] = [sheet.foot[0] * zoom, sheet.foot[1] * zoom];
  const height = small ? STAGE.small : STAGE.full;
  // O pé fica na linha de baixo; a sombra e o que está no chão passam dela.
  return (
    <span aria-hidden className="pointer-events-none relative block shrink-0" style={{ width: small ? footX * 1.7 : sheet.width * zoom, height }}>
      <SheetMascot sheet={sheet} mascot={mascot} mood={mood} zoom={zoom} className="absolute" style={{ left: 0, top: height - footY - 2, ...(small && { clipPath: `inset(0 ${sheet.width * zoom - footX * 1.75}px 0 0)` }) }} />
    </span>
  );
}
