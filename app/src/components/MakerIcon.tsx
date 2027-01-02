import { makerIcon } from "@/lib/model-makers";
import type { Brand } from "@/lib/brands";
import { BrandDot } from "./StatusBadge";

/** O ícone da empresa do modelo, na cor do texto; sem ícone, a bolinha da marca. Decorativo: o texto ao lado dá o nome. */
export function MakerIcon({ maker, brand }: { maker: string | null; brand: Brand }) {
  const src = makerIcon(maker);
  return (
    <span aria-hidden data-maker={src ? maker : undefined} className="inline-flex size-3.5 shrink-0 items-center justify-center">
      {src
        ? <span className="size-full bg-current mask-contain mask-center mask-no-repeat" style={{ maskImage: `url("${src}")` }} />
        : <BrandDot brand={brand} />}
    </span>
  );
}
