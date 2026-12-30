// Os pacotes visuais do Mundo (Ao vivo): uma pasta em `src/skins/` com um `skin.json` e as artes. Pasta nova aparece sozinha nas
// opções. O pacote é só dado: posição, clique e texto são do palco (`components/live-wall/world/`), e o que acontece, de
// `lib/live-world.ts`. Como montar um: docs/contribuir/pacotes-visuais.md.
import type { CompanionMood } from "@/lib/companion";
import type { Mascot } from "@/lib/user-settings";

export type Spot = readonly [x: number, y: number];
/** A cor no modo claro (dia) e no escuro (noite). */
type DayNight = readonly [day: string, night: string];

/** Uma arte: um SVG ou PNG da pasta. Com `frames`, os quadros ficam lado a lado, na horizontal. Medidas em pontos da arte. */
export interface PieceSpec {
  art: string;
  /** A arte do modo escuro, já com as luzes dela; sem isso, vale `art` com o filtro `night` do pacote. */
  night?: string;
  size: Spot;
  /** O ponto que encosta no chão. */
  foot?: Spot;
  frames?: number;
  /** Quanto dura uma volta dos quadros. */
  seconds?: number;
  /** De onde sai o facho (o farol) e onde sentam os passageiros (o barco). */
  light?: Spot;
  seats?: readonly Spot[];
}

/** O chão. Quantos lugares ele tem diz para que tamanho de equipe serve. */
export interface TerrainSpec extends PieceSpec {
  spots: readonly Spot[];
  /** Onde ficam as peças que dizem o estado. */
  places: { corner: Spot; sky: Spot; dock: Spot; mail: Spot; flag: Spot };
}

export const PIECES = ["house", "tower", "mill", "cloud", "flag", "crates", "tent", "boat", "mail"] as const;
export type PieceName = (typeof PIECES)[number];

interface HomeSpec extends PieceSpec {
  places: { house: Spot; tower: Spot; mill: Spot };
}

/** A folha dos mascotes: uma linha por mascote, e em cada uma os gestos, com os quadros de cada gesto juntos. */
interface SheetSpec extends PieceSpec {
  mascots: readonly Mascot[];
  moods: readonly CompanionMood[];
}

export interface SkinSpec {
  name: { en: string; pt: string };
  /** O pacote que empresta o que falta neste. */
  base?: string;
  /** Pixels de tela por ponto da arte. */
  scale?: number;
  /** Pontos do arquivo por ponto da arte. Com 2 ou mais, a pixel art encolhe sem ficar com pixels de tamanhos diferentes. */
  density?: number;
  pixelated?: boolean;
  sea?: DayNight;
  trail?: DayNight;
  /** O filtro CSS que escurece as artes sem `night`. */
  night?: string;
  home?: HomeSpec;
  /** Do menor para o maior. */
  terrains?: readonly TerrainSpec[];
  pieces?: Partial<Record<PieceName, PieceSpec>>;
  /** Sem folha, valem os mascotes do companheiro, em SVG. */
  mascots?: SheetSpec;
}

/** A arte pronta para a tela: endereço resolvido e medidas em pixels. */
export interface Art {
  url: string;
  nightUrl: string | null;
  nightFilter: string | null;
  pixelated: boolean;
  /** O arquivo já vem ampliado: só de perto ele precisa crescer sem suavizar. */
  dense: boolean;
  scale: number;
  width: number;
  height: number;
  foot: Spot;
  frames: number;
  seconds: number;
}
export type Piece = Art & { light: Spot | null; seats: readonly Spot[] };
export type Terrain = Art & Pick<TerrainSpec, "spots" | "places">;

export interface Skin {
  id: string;
  sea: DayNight;
  trail: DayNight;
  home: Art & Pick<HomeSpec, "places">;
  terrains: readonly Terrain[];
  pieces: Record<PieceName, Piece>;
  mascots: (Art & Pick<SheetSpec, "mascots" | "moods">) | null;
}

const folder = (path: string) => path.split("/").at(-2)!;
export const SKIN_SPECS: Readonly<Record<string, SkinSpec>> = Object.fromEntries(
  Object.entries(import.meta.glob<SkinSpec>("../skins/*/skin.json", { eager: true, import: "default" })).map(([path, spec]) => [folder(path), spec]),
);
const ART = Object.fromEntries(
  Object.entries(import.meta.glob<string>("../skins/*/*.{svg,png}", { eager: true, query: "?url", import: "default" }))
    .map(([path, url]) => [path.split("/").slice(-2).join("/"), url]),
);

export const DEFAULT_SKIN = "island";
export const SKINS = Object.keys(SKIN_SPECS).sort((a, b) => Number(b === DEFAULT_SKIN) - Number(a === DEFAULT_SKIN) || a.localeCompare(b));
export const skinName = (id: string, language: string) => SKIN_SPECS[id]!.name[language.startsWith("pt") ? "pt" : "en"];

/** Junta um pacote com a base dele. Uma peça emprestada mantém a escala e o filtro do pacote de onde veio. */
export function buildSkin(id: string, specs = SKIN_SPECS, art = ART, seen: readonly string[] = []): Skin {
  const spec = specs[id];
  if (!spec) throw new Error(`pacote visual desconhecido: ${id}`);
  if (seen.includes(id)) throw new Error(`pacotes visuais em círculo: ${[...seen, id].join(" → ")}`);
  const base = spec.base ? buildSkin(spec.base, specs, art, [...seen, id]) : null;
  const scale = spec.scale ?? 1;
  const at = ([x, y]: Spot): Spot => [x * scale, y * scale];
  const places = <K extends string>(all: Record<K, Spot>) => Object.fromEntries(Object.entries<Spot>(all).map(([key, spot]) => [key, at(spot)])) as Record<K, Spot>;
  const file = (name: string) => {
    const url = art[`${id}/${name}`];
    if (!url) throw new Error(`falta a arte ${id}/${name}`);
    return url;
  };
  const build = (piece: PieceSpec): Art => ({
    url: file(piece.art), nightUrl: piece.night ? file(piece.night) : null, nightFilter: piece.night ? null : spec.night ?? null,
    pixelated: spec.pixelated ?? false, dense: (spec.density ?? 1) > 1, scale, width: piece.size[0] * scale, height: piece.size[1] * scale,
    foot: at(piece.foot ?? [piece.size[0] / 2, piece.size[1]]), frames: piece.frames ?? 1, seconds: piece.seconds ?? 1,
  });
  const need = <T>(value: T | null | undefined, what: string): T => {
    if (value == null) throw new Error(`o pacote ${id} não tem ${what}, nem uma base que tenha`);
    return value;
  };
  return {
    id,
    sea: need(spec.sea ?? base?.sea, "sea"),
    trail: need(spec.trail ?? base?.trail, "trail"),
    home: need(spec.home ? { ...build(spec.home), places: places(spec.home.places) } : base?.home, "home"),
    terrains: need(spec.terrains?.map((terrain) => ({ ...build(terrain), spots: terrain.spots.map(at), places: places(terrain.places) })) ?? base?.terrains, "terrains"),
    pieces: Object.fromEntries(PIECES.map((name) => {
      const own = spec.pieces?.[name];
      return [name, need(own ? { ...build(own), light: own.light ? at(own.light) : null, seats: (own.seats ?? []).map(at) } : base?.pieces[name], name)];
    })) as Record<PieceName, Piece>,
    mascots: spec.mascots ? { ...build(spec.mascots), mascots: spec.mascots.mascots, moods: spec.mascots.moods } : base?.mascots ?? null,
  };
}

const built = new Map<string, Skin>();
/** O pacote escolhido; o que não existe mais cai no padrão. */
export function skinOf(id: string): Skin {
  const known = id in SKIN_SPECS ? id : DEFAULT_SKIN;
  const skin = built.get(known) ?? buildSkin(known);
  built.set(known, skin);
  return skin;
}

/** O menor terreno em que cabem `count` mascotes; passando do maior, os outros viram um número. */
export const terrainFor = (skin: Skin, count: number): Terrain => skin.terrains.find((terrain) => terrain.spots.length >= count) ?? skin.terrains.at(-1)!;
