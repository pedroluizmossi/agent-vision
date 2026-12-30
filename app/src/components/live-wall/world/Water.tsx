import type { CSSProperties } from "react";
import { useViewportStore } from "@xyflow/react";
import type { Skin } from "@/lib/skins";

/** O mar embaixo de tudo: um ladrilho que anda e cresce com o mapa. Separado para que só ele se redesenhe ao arrastar. */
export function Water({ skin }: { skin: Skin }) {
  const [x, y, zoom] = useViewportStore((state) => state.transform);
  const { water, sea } = skin;
  return (
    <div
      aria-hidden data-dense={water?.dense || undefined} data-pixelated={water?.pixelated || undefined} className="av-world-water absolute inset-0"
      style={{
        backgroundColor: `light-dark(${sea[0]}, ${sea[1]})`,
        ...(water && {
          "--art": `url("${water.url}")`, "--art-night": `url("${water.nightUrl ?? water.url}")`,
          backgroundSize: `${water.width * zoom}px ${water.height * zoom}px`, backgroundPosition: `${x}px ${y}px`,
        }),
      } as CSSProperties}
    />
  );
}
