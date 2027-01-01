// O que os pacotes da loja põem na tela: visuais e mascotes prontos, e as escolhas que eles acrescentam às do app. Quem monta é
// `lib/packages.ts`, no shell; aqui ficam o contexto e os hooks de quem desenha. Fora do app (testes, prévias) não há pacote nenhum.
import { createContext, useContext, useEffect } from "react";
import type { AgentKind, Localized } from "@/api";
import { mascotOf, type CompanionMood } from "@/lib/companion";
import { packageOf, type PackageItemId } from "@/lib/package-id";
import type { PackageTheme } from "@/lib/package-themes";
import { useUserSettings } from "@/lib/settings-context";
import { skinOf, type MascotSheet, type Skin } from "@/lib/skins";
import type { Mascot } from "@/lib/user-settings";

export interface PackageChoice {
  id: PackageItemId;
  name: Localized;
}

/** Um ícone, com o tema que combina com ele. */
export interface IconChoice extends PackageChoice {
  theme: PackageItemId | null;
}

export interface PackageArt {
  /** Só os já carregados: os em uso, os em prévia e os que uma tela pediu. */
  skins: ReadonlyMap<string, Skin>;
  mascots: ReadonlyMap<string, MascotSheet>;
  /** O endereço de cada ícone do app. */
  icons: ReadonlyMap<string, string>;
  /** Tudo o que está instalado e dá para escolher. */
  choices: { theme: readonly (PackageChoice & PackageTheme)[]; skin: readonly PackageChoice[]; mascot: readonly PackageChoice[]; icon: readonly IconChoice[] };
  /** A lista dos instalados ou as imagens de um deles ainda estão chegando. */
  loading: boolean;
  /** Pede as imagens de um pacote que ninguém está usando. */
  need: (pkg: string) => void;
}

const NONE: PackageArt = { skins: new Map(), mascots: new Map(), icons: new Map(), choices: { theme: [], skin: [], mascot: [], icon: [] }, loading: false, need: () => {} };
export const PackageArtContext = createContext<PackageArt>(NONE);

/** O visual pelo id. Enquanto as imagens de um da loja não chegam, e se elas falharem, vale o padrão. */
export function useSkin(id: string): Skin {
  return useContext(PackageArtContext).skins.get(id) ?? skinOf(id);
}

/** O visual é da loja e ainda está chegando: quem desenha espera, em vez de piscar o padrão. */
export function useSkinPending(id: string): boolean {
  const { skins, loading } = useContext(PackageArtContext);
  return loading && packageOf(id) != null && !skins.has(id);
}

/** Pede as imagens do pacote de onde o item vem; o que é do app não precisa. */
export function useNeedArt(id: string) {
  const { need } = useContext(PackageArtContext);
  const pkg = packageOf(id);
  useEffect(() => { if (pkg) need(pkg); }, [need, pkg]);
}

export interface MascotLook {
  mascot: Mascot;
  /** A folha de onde ele sai: a dele, na loja, ou a do visual. Sem folha, o mascote do app é desenhado em SVG. */
  sheet: MascotSheet | null;
  /** O mascote é da loja e as imagens ainda não chegaram: nada aparece no lugar. */
  pending: boolean;
}

/** Como desenhar um mascote num visual. O da loja leva a própria folha para qualquer um. */
export function useMascotLooks(skin: Skin): (mascot: Mascot) => MascotLook {
  const { mascots } = useContext(PackageArtContext);
  return (mascot) => {
    if (!packageOf(mascot)) return { mascot, sheet: skin.mascots, pending: false };
    const sheet = mascots.get(mascot) ?? null;
    return { mascot, sheet, pending: !sheet };
  };
}

/** O mascote de cada CLI no Mundo, pela escolha do companheiro. */
export function useWorldMascots(skin: Skin): (agent: AgentKind) => MascotLook {
  const { companion, cliMascots } = useUserSettings();
  const look = useMascotLooks(skin);
  return (agent) => look(mascotOf(companion === "off" ? "cli" : companion, agent, cliMascots));
}

const STILL: ReadonlySet<CompanionMood> = new Set(["resting", "failed", "stalled"]);

/** O gesto a mostrar. Um mascote da loja pode não trazer todos: no que falta, ele trabalha ou descansa. */
export function moodOn({ mascot, sheet }: MascotLook, mood: CompanionMood): CompanionMood {
  if (!sheet || !packageOf(mascot) || sheet.moods.includes(mood)) return mood;
  return !STILL.has(mood) && sheet.moods.includes("working") ? "working" : "resting";
}
