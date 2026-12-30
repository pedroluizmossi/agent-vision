import type { CSSProperties } from "react";
import type { AgentKind } from "@/api";
import { Companion } from "@/components/companion/Companion";
import { AGENT_BRAND } from "@/lib/brands";
import { mascotOf, type CompanionMood } from "@/lib/companion";
import { useUserSettings } from "@/lib/settings-context";
import type { Skin } from "@/lib/skins";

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
  const { companion } = useUserSettings();
  const mascot = mascotOf(companion === "off" ? "cli" : companion, agent);
  const { width, height } = mascotBox(skin, small);
  const sheet = skin.mascots;
  const row = sheet?.mascots.indexOf(mascot) ?? -1;
  const column = sheet?.moods.indexOf(mood) ?? -1;
  if (sheet && row >= 0 && column >= 0) {
    return (
      <span
        aria-hidden
        data-pixelated={sheet.pixelated || undefined}
        data-dense={sheet.dense || undefined}
        data-animated={(sheet.frames > 1 && mood !== "resting" && mood !== "failed") || undefined}
        className="av-sheet block"
        style={{
          width, height, "--art": `url("${sheet.url}")`, "--x": `${-column * sheet.frames * width}px`, "--y": `${-row * height}px`, "--w": `${width}px`,
          "--sheet-w": `${sheet.moods.length * sheet.frames * width}px`, "--sheet-h": `${sheet.mascots.length * height}px`, "--frames": sheet.frames, "--seconds": `${sheet.seconds}s`,
        } as CSSProperties}
      />
    );
  }
  return (
    <span aria-hidden data-brand={AGENT_BRAND[agent]} className="av-vector block" style={{ width, height }}>
      <Companion mascot={mascot} mood={mood} />
    </span>
  );
}
