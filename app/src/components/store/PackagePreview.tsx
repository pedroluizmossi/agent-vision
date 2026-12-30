// As miniaturas da loja: o pacote desenhado com as peças de verdade, em vez de uma imagem à parte que pode envelhecer.
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { ImageOffIcon, PackageIcon } from "lucide-react";
import type { PackageItem } from "@/api";
import { onSheet, SheetMascot } from "@/components/companion/SheetMascot";
import { PieceArt, PieceAt } from "@/components/live-wall/world/PieceArt";
import { cx } from "@/lib/cx";
import type { CompanionMood } from "@/lib/companion";
import { packageItemId } from "@/lib/package-id";
import { themeStyle, type ThemeColors } from "@/lib/package-themes";
import { usePackagePreview, type LoadedArt, type PackageView } from "@/lib/packages";
import type { MascotSheet, Skin } from "@/lib/skins";

/** O app em miniatura com as cores do tema, num dos dois modos. */
function ThemeHalf({ colors, scheme, large }: { colors: ThemeColors; scheme: "light" | "dark"; large: boolean }) {
  return (
    <span style={{ ...themeStyle(colors), colorScheme: scheme } as CSSProperties} className="bg-bg text-fg flex h-full min-w-0 flex-1">
      <span className="border-line flex w-1/4 shrink-0 flex-col gap-1.5 border-e bg-[oklch(from_var(--ui-background)_calc(l_-_0.028)_c_h)] p-2">
        <span className="h-1.5 w-4/5 rounded-pill bg-[var(--av-preset-primary)]" />
        <span className="bg-muted-fg h-1 w-3/5 rounded-pill" />
        <span className="bg-muted-fg h-1 w-2/3 rounded-pill" />
      </span>
      <span className="flex min-w-0 flex-1 flex-col justify-center gap-2 p-2.5">
        {(large ? [0, 1, 2] : [0]).map((row) => (
          <span key={row} className="border-line flex flex-col gap-1.5 rounded-sm border bg-[var(--av-surface)] p-2">
            <span className="bg-fg h-1.5 w-3/4 rounded-pill" />
            <span className="bg-muted-fg h-1 w-full rounded-pill" />
            <span className="bg-muted-fg h-1 w-1/2 rounded-pill" />
          </span>
        ))}
        <span className="flex items-center gap-1.5">
          <span className="grid h-4 w-12 place-items-center rounded-sm bg-[var(--av-preset-primary)]"><span className="h-1 w-6 rounded-pill bg-[var(--av-preset-primary-foreground)]" /></span>
          <span className="bg-muted h-4 w-8 rounded-sm" />
        </span>
      </span>
    </span>
  );
}

/** Um pedaço do Mundo: o terreno de casa e um projeto com dois mascotes, se o visual traz os dele. */
function SkinScene({ skin, zoom }: { skin: Skin; zoom: number }) {
  const { home, pieces, water, sea, mascots } = skin;
  const land = skin.terrains.find((terrain) => terrain.spots.length > 1) ?? skin.terrains[0]!;
  const figures = mascots ? Object.keys(mascots.urls).slice(0, land.spots.length).slice(0, 2) : [];
  return (
    <span className="relative block size-full overflow-hidden">
      <span className="av-world-water absolute inset-0" style={{
        backgroundColor: `light-dark(${sea[0]}, ${sea[1]})`,
        ...(water && { "--art": `url("${water.url}")`, "--art-night": `url("${water.nightUrl ?? water.url}")`, backgroundSize: `${water.width * zoom}px ${water.height * zoom}px` }),
      } as CSSProperties} />
      <span className="absolute start-1/2 top-1/2 flex -translate-x-1/2 -translate-y-1/2 items-center gap-12" style={{ scale: `${zoom}` }}>
        <span className="relative block shrink-0" style={{ width: home.width, height: home.height }}>
          <PieceArt art={home} />
          <PieceAt art={pieces.house} at={home.places.house} />
          <PieceAt art={pieces.mill} at={home.places.mill} />
          <PieceAt art={pieces.tower} at={home.places.tower} />
        </span>
        <span className="relative block shrink-0" style={{ width: land.width, height: land.height }}>
          <PieceArt art={land} />
          {mascots && figures.map((figure, i) => (
            <SheetMascot key={figure} sheet={mascots} mascot={figure as never} mood="working" className="absolute"
              style={{ left: land.spots[i]![0] - mascots.foot[0], top: land.spots[i]![1] - mascots.foot[1] }} />
          ))}
        </span>
      </span>
    </span>
  );
}

const GESTURES: readonly CompanionMood[] = ["working", "asking", "resting", "done"];

function MascotRow({ id, sheet, count, height }: { id: string; sheet: MascotSheet; count: number; height: number }) {
  const moods = GESTURES.filter((mood) => onSheet(sheet, id as never, mood)).slice(0, count);
  const zoom = Math.min(1, height / sheet.height);
  return (
    <span className="bg-muted flex size-full items-center justify-center gap-1 overflow-hidden">
      {moods.map((mood) => <SheetMascot key={mood} sheet={sheet} mascot={id as never} mood={mood} zoom={zoom} className="shrink-0" />)}
    </span>
  );
}

function ItemPreview({ pkg, item, art, large }: { pkg: string; item: PackageItem; art: LoadedArt; large: boolean }) {
  if (item.type === "theme") {
    return <span className="flex size-full"><ThemeHalf colors={item.colors} scheme="light" large={large} /><ThemeHalf colors={item.colors} scheme="dark" large={large} /></span>;
  }
  const id = packageItemId(pkg, item.id);
  const skin = art.skins.get(id);
  if (skin) return <SkinScene skin={skin} zoom={large ? 0.6 : 0.34} />;
  const sheet = art.mascots.get(id);
  if (sheet) return <MascotRow id={id} sheet={sheet} count={large ? 4 : 2} height={large ? 140 : 108} />;
  return <Missing />;
}

const Missing = () => <span className="bg-muted text-muted-fg grid size-full place-items-center"><ImageOffIcon aria-hidden className="size-6" /></span>;

/** O primeiro item do pacote. Sem as imagens (grande demais, ou a loja não respondeu), fica só o lugar delas. */
export function PackagePreview({ pkg, large = false }: { pkg: PackageView; large?: boolean }) {
  const { t } = useTranslation();
  const { data, isError, isFetching } = usePackagePreview(pkg, large);
  return (
    <span className={cx("block w-full overflow-hidden", large ? "h-64" : "h-36")}>
      {data ? <ItemPreview pkg={pkg.id} item={pkg.items[0]!} art={data} large={large} />
        : isError ? <Missing />
        : (
          <span className="bg-muted text-muted-fg grid size-full place-items-center">
            <PackageIcon aria-hidden className="size-6" />
            {isFetching && <span className="sr-only">{t("store.previewLoading")}</span>}
          </span>
        )}
    </span>
  );
}
