import type { CompanionMood } from "@/lib/companion";
import { moodOn, useMascotLooks, useNeedArt, useSkin } from "@/lib/package-art";
import { isPackageItem } from "@/lib/package-id";
import type { Mascot } from "@/lib/user-settings";
import { Companion } from "./Companion";
import { onSheet, SheetMascot } from "./SheetMascot";

/** A altura, em pontos da arte, entre o pé e o alto do que ele mostra: o balão de quem pensa ou pergunta. */
const STAGE = { full: 60, small: 28 };

/** O companheiro fora do Mundo, no mesmo visual dele: com a folha do pacote, se ela existe, ou em SVG. */
export function SkinCompanion({ skin, mascot, mood, small = false }: { skin: string; mascot: Mascot; mood: CompanionMood; small?: boolean }) {
  const look = useMascotLooks(useSkin(skin))(mascot);
  useNeedArt(mascot);
  const { sheet } = look;
  const shown = moodOn(look, mood);
  const height = small ? STAGE.small : STAGE.full;
  if (!onSheet(sheet, mascot, shown)) {
    // O lugar dele fica guardado até as imagens chegarem.
    return isPackageItem(mascot) ? <span aria-hidden className="block shrink-0" style={{ width: height, height }} /> : <Companion mascot={mascot} mood={mood} small={small} />;
  }
  // Um pixel da arte por pixel da tela, ou metade disso nos pequenos.
  const zoom = (small ? 0.5 : 1) / sheet.scale;
  const [footX, footY] = [sheet.foot[0] * zoom, sheet.foot[1] * zoom];
  // O pé fica na linha de baixo; a sombra e o que está no chão passam dela.
  return (
    <span aria-hidden className="pointer-events-none relative block shrink-0" style={{ width: small ? footX * 1.7 : sheet.width * zoom, height }}>
      <SheetMascot sheet={sheet} mascot={mascot} mood={shown} zoom={zoom} className="absolute" style={{ left: 0, top: height - footY - 2, ...(small && { clipPath: `inset(0 ${sheet.width * zoom - footX * 1.75}px 0 0)` }) }} />
    </span>
  );
}
