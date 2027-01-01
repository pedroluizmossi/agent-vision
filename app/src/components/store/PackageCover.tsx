// As capas da loja. A de um tema, visual, mascote ou ícone é desenhada com as peças dele; a de um plugin é um print; as outras o app desenha com os
// textos da vitrine e as cores de quem está olhando.
import type { CSSProperties, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BookOpenIcon, BotIcon, ImageOffIcon, PackageIcon, PlugIcon, PuzzleIcon, WorkflowIcon } from "lucide-react";
import type { PackageItem, PageCover, PageShot } from "@/api";
import { onSheet, SheetMascot } from "@/components/companion/SheetMascot";
import { PieceArt, PieceAt } from "@/components/live-wall/world/PieceArt";
import { pluginIcons } from "@/components/PluginWindows";
import { cx } from "@/lib/cx";
import type { CompanionMood } from "@/lib/companion";
import { packageItemId } from "@/lib/package-id";
import { themeStyle, type ThemeColors } from "@/lib/package-themes";
import { localized, packageClass, packageType, pluginItem, usePackagePreview, type LoadedArt, type PackageView } from "@/lib/packages";
import type { MascotSheet, Skin } from "@/lib/skins";
import { useShot } from "@/lib/store-page";

/** Onde a capa está. As peças de um visual e de um mascote têm tamanho fixo, então cada lugar diz quanto encolher. */
export type CoverSize = "thumb" | "cell" | "card" | "page";
const SCENE_ZOOM: Record<CoverSize, number> = { thumb: 0.12, cell: 0.17, card: 0.34, page: 0.7 };
const MASCOTS: Record<CoverSize, { count: number; height: number }> = {
  thumb: { count: 2, height: 32 }, cell: { count: 2, height: 42 }, card: { count: 4, height: 56 }, page: { count: 4, height: 140 },
};

/** Uma folha cujo texto acompanha o tamanho da capa: do cartão pequeno à página, o desenho é o mesmo. */
const Sheet = ({ size, className, children }: { size: string; className?: string; children: ReactNode }) => (
  <span className="bg-muted text-fg block size-full overflow-hidden [container-type:size]">
    <span className={cx("flex size-full text-start", className)} style={{ fontSize: `min(${size})`, lineHeight: 1.4 }}>{children}</span>
  </span>
);

/** O app em miniatura com as cores do tema, num dos dois modos. */
function ThemeHalf({ colors, scheme }: { colors: ThemeColors; scheme: "light" | "dark" }) {
  const line = (width: string, tone = "bg-muted-fg", height = "h-[.4em]") => <span className={cx(height, tone)} style={{ width }} />;
  return (
    <span style={{ ...themeStyle(colors), colorScheme: scheme } as CSSProperties} className="bg-bg text-fg flex h-full min-w-0 flex-1 overflow-hidden">
      <span className="border-line flex w-1/4 shrink-0 flex-col gap-[.7em] border-e bg-[oklch(from_var(--ui-background)_calc(l_-_0.028)_c_h)] px-[.8em] py-[1em]">
        {line("100%", "bg-[var(--av-preset-primary)]", "h-[.6em]")}{line("75%")}{line("85%")}
      </span>
      <span className="flex min-w-0 flex-1 flex-col justify-center gap-[.9em] p-[1em]">
        <span className="border-line flex flex-col gap-[.6em] border bg-[var(--av-surface)] p-[.9em]">{line("70%", "bg-fg", "h-[.6em]")}{line("100%")}{line("50%")}</span>
        <span className="flex gap-[.6em]"><span className="h-[1.7em] w-[4.4em] bg-[var(--av-preset-primary)]" /><span className="border-line bg-muted h-[1.7em] w-[3em] border" /></span>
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

function MascotRow({ id, sheet, size }: { id: string; sheet: MascotSheet; size: CoverSize }) {
  const { count, height } = MASCOTS[size];
  const moods = GESTURES.filter((mood) => onSheet(sheet, id as never, mood)).slice(0, count);
  return (
    <span className="bg-muted flex size-full items-center justify-center gap-1 overflow-hidden">
      {moods.map((mood) => <SheetMascot key={mood} sheet={sheet} mascot={id as never} mood={mood} zoom={Math.min(1.5, height / sheet.height)} className="shrink-0" />)}
    </span>
  );
}

function LookCover({ pkg, size }: { pkg: PackageView; size: CoverSize }) {
  const { t } = useTranslation();
  const item = pkg.items.find((one) => one.type === "icon") ?? pkg.items[0]!;
  const { data, isError, isFetching } = usePackagePreview(pkg, size === "page");
  if (item.type === "theme") {
    return <Sheet size="3.4cqw, 7cqh"><ThemeHalf colors={item.colors} scheme="light" /><ThemeHalf colors={item.colors} scheme="dark" /></Sheet>;
  }
  // Sem as imagens (grande demais, ou a loja não respondeu), fica só o lugar delas.
  if (isError) return <Missing />;
  if (!data) return <Missing icon={<PackageIcon aria-hidden className="size-6" />} note={isFetching ? t("store.previewLoading") : undefined} />;
  return <Art item={item} id={packageItemId(pkg.id, item.id)} art={data} size={size} />;
}

function Art({ item, id, art, size }: { item: PackageItem; id: string; art: LoadedArt; size: CoverSize }) {
  const skin = item.type === "skin" ? art.skins.get(id) : undefined;
  if (skin) return <SkinScene skin={skin} zoom={SCENE_ZOOM[size]} />;
  const icon = art.icons.get(id);
  if (icon) return <span className="bg-muted grid size-full place-items-center overflow-hidden"><img src={icon} alt="" className="h-2/3 max-w-2/3 object-contain" /></span>;
  const sheet = art.mascots.get(id);
  return sheet ? <MascotRow id={id} sheet={sheet} size={size} /> : <Missing />;
}

const Missing = ({ icon = <ImageOffIcon aria-hidden className="size-6" />, note }: { icon?: ReactNode; note?: string }) => (
  <span className="bg-muted text-muted-fg grid size-full place-items-center">{icon}{note && <span className="sr-only">{note}</span>}</span>
);

/** Um print, no modo claro ou no escuro. `alt` só na página: num cartão, o nome do pacote já diz o que é. */
export function Shot({ shot, whole = false, alt = "" }: { shot: PageShot; whole?: boolean; alt?: string }) {
  const { data, isError } = useShot(shot);
  if (isError) return <Missing />;
  return data ? <img src={data} alt={alt} className={cx("size-full", whole ? "object-contain" : "object-cover object-left-top")} /> : <span className="bg-muted block size-full" />;
}

function Drawn({ cover }: { cover: Exclude<PageCover, { kind: "image" }> }) {
  const language = useTranslation().i18n.language;
  const say = (text: Parameters<typeof localized>[0]) => localized(text, language);
  switch (cover.kind) {
    case "text":
      return (
        <Sheet size="4cqw, 9cqh, 1.4rem" className="flex-col justify-center gap-[.7em] px-[1.8em] font-mono">
          <span className="text-muted-fg line-through">{say(cover.before)}</span>
          <span className="font-medium">{say(cover.title)}</span>
          <span className="text-muted-fg">{say(cover.text)}</span>
        </Sheet>
      );
    case "document":
      return (
        <Sheet size="3.6cqw, 7.6cqh, 1.25rem" className="justify-center">
          <span className="border-line mt-[1.5em] flex w-3/4 flex-col border bg-[var(--av-surface)] px-[1.6em] py-[1.3em]">
            <span className="text-[1.12em] font-semibold">{say(cover.title)}</span>
            <span className="text-muted-fg text-[.85em]">{say(cover.note)}</span>
            <span className="mt-[.8em] text-[.9em] font-semibold">{say(cover.heading)}</span>
            <span className="text-[.9em]">{say(cover.text)}</span>
          </span>
        </Sheet>
      );
    case "question":
      return (
        <Sheet size="3.9cqw, 8.6cqh, 1.35rem" className="flex-col justify-center gap-[.9em] px-[1.8em]">
          <span className="bg-fg text-bg max-w-[84%] self-end px-[.9em] py-[.55em]">{say(cover.ask)}</span>
          <span className="flex flex-col font-mono text-[.9em]"><span className="text-muted-fg">{cover.tool}</span><span className="font-medium">{say(cover.answer)}</span></span>
        </Sheet>
      );
    case "flow":
      return (
        <Sheet size="3.4cqw, 7.6cqh, 1.2rem" className="items-center justify-center">
          {cover.steps.map((column, at) => (
            <span key={at} className="flex items-center">
              {at > 0 && <span className="bg-input h-px w-[1.4em]" />}
              <span className={cx("relative flex flex-col gap-[1em]", column.length > 1 && at < cover.steps.length - 1 && "me-[.9em]")}>
                {/* Os que andam juntos se encontram antes do passo seguinte. */}
                {column.length > 1 && at < cover.steps.length - 1 && <span className="border-input absolute inset-y-[22%] -end-[.9em] w-[.9em] border border-s-0" />}
                {column.map((step, row) => (
                  <span key={row} className={cx("border-input border px-[.8em] py-[.7em] leading-tight font-medium", step.strong ? "bg-fg text-bg" : "bg-[var(--av-surface)]")}
                    style={cover.steps.length < 3 ? { width: "8.6em" } : undefined}>{say(step.name)}</span>
                ))}
              </span>
            </span>
          ))}
        </Sheet>
      );
  }
}

const TYPE_ICON = { connection: PlugIcon, skill: BookOpenIcon, preset: BotIcon, workflow: WorkflowIcon };

/** A capa de um pacote. Ocupa o lugar que recebe, e não é lida: quem a contém diz o nome do pacote. */
export function PackageCover({ pkg, size = "card" }: { pkg: PackageView; size?: CoverSize }) {
  const language = useTranslation().i18n.language;
  const cover = pkg.page?.cover;
  if (cover?.kind === "image") return <Shot shot={cover.image} />;
  if (cover) return <span aria-hidden className="block size-full"><Drawn cover={cover} /></span>;
  if (packageClass(pkg) === "look") return <LookCover pkg={pkg} size={size} />;
  // Sem capa, o ícone que o plugin usa no app, ou o do tipo, com o nome.
  const Icon = pluginIcons[pluginItem(pkg)?.offers.icon as keyof typeof pluginIcons] ?? TYPE_ICON[packageType(pkg) as keyof typeof TYPE_ICON] ?? PuzzleIcon;
  return (
    <span aria-hidden className="text-muted-fg block size-full">
      <Sheet size="7cqw, 16cqh, 2.4rem" className="text-muted-fg items-center justify-center gap-[.5em] px-[.6em] font-medium"><Icon className="size-[1.3em] shrink-0" strokeWidth={1.5} /><span className="truncate">{localized(pkg.name, language)}</span></Sheet>
    </span>
  );
}
