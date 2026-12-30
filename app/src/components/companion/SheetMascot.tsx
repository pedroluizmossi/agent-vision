import type { CSSProperties } from "react";
import type { CompanionMood } from "@/lib/companion";
import type { Skin } from "@/lib/skins";
import type { Mascot } from "@/lib/user-settings";

type Sheet = NonNullable<Skin["mascots"]>;

/** Se a folha do pacote tem este mascote neste gesto. */
export const onSheet = (sheet: Sheet | null, mascot: Mascot, mood: CompanionMood): sheet is Sheet =>
  sheet != null && sheet.urls[mascot] != null && sheet.moods.includes(mood);

/** Um mascote da folha de um pacote visual (`lib/skins.ts`), com `zoom` vezes o tamanho dele no Mundo. Parado ou triste, não se mexe. */
export function SheetMascot({ sheet, mascot, mood, zoom = 1, className, style }: {
  sheet: Sheet;
  mascot: Mascot;
  mood: CompanionMood;
  zoom?: number;
  className?: string;
  style?: CSSProperties;
}) {
  const [width, height] = [sheet.width * zoom, sheet.height * zoom];
  return (
    <span
      aria-hidden
      data-mascot={mascot}
      data-mood={mood}
      data-pixelated={sheet.pixelated || undefined}
      data-dense={sheet.dense || undefined}
      data-animated={(sheet.frames > 1 && mood !== "resting" && mood !== "failed") || undefined}
      className={`av-sheet block ${className ?? ""}`}
      style={{
        width, height, "--art": `url("${sheet.urls[mascot]}")`, "--x": `${-sheet.moods.indexOf(mood) * sheet.frames * width}px`, "--y": "0px",
        "--w": `${width}px`, "--sheet-w": `${sheet.moods.length * sheet.frames * width}px`, "--sheet-h": `${height}px`,
        "--frames": sheet.frames, "--seconds": `${sheet.seconds}s`, ...style,
      } as CSSProperties}
    />
  );
}
