// A loja e os pacotes instalados (ADR 0099). O daemon baixa, confere e guarda; aqui ficam as consultas e o que o shell faz com o que está
// instalado: põe os temas na página, monta visuais e mascotes e aplica a prévia do Experimentar.
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useMutation, useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, ApiError, type InstalledPackage, type Localized, type PackageContent, type PackageItem, type PackageRef, type StorePackage, type StoreView } from "@/api";
import type { PackageArt, PackageChoice } from "@/lib/package-art";
import { isPackageItem, packageItemId, packageOf, type PackageType } from "@/lib/package-id";
import { applyPackageThemes, saveBootTheme, themeCss, type PackageTheme } from "@/lib/package-themes";
import { buildMascot, buildPackageSkin, setPackageSkins, type MascotSheet, type MascotSpec, type Skin, type SkinSpec } from "@/lib/skins";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

export const PACKAGES_KEY = ["packages"] as const;
export const STORE_KEY = ["store"] as const;
const contentKey = (id: string, version: string) => ["package-content", id, version] as const;
/** O daemon guarda a resposta por horas; reabrir a tela não precisa perguntar de novo a cada vez. */
const STORE_FRESH_MS = 5 * 60_000;

export const localized = (text: Localized, language: string) => (language.startsWith("pt") ? text.pt : text.en);

export function usePackages() {
  return useQuery({ queryKey: PACKAGES_KEY, queryFn: api.packages, retry: false });
}

const storeQuery = { queryKey: STORE_KEY, queryFn: () => api.store(), retry: false, staleTime: STORE_FRESH_MS };
export const useStore = () => useQuery(storeQuery);

/** Recarregar: pergunta de novo à loja, sem esperar o prazo da resposta guardada. */
export function useRefreshStore() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: () => api.store(true), onSuccess: (view) => qc.setQueryData<StoreView>(STORE_KEY, view) });
}

const reread = (qc: QueryClient) => Promise.all([qc.invalidateQueries({ queryKey: PACKAGES_KEY }), qc.invalidateQueries({ queryKey: STORE_KEY })]);

export function useInstallPackage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (wanted: PackageRef) => api.installPackage(wanted),
    onSuccess: ({ id, version }, wanted) => {
      // A prévia já trouxe as imagens: o pacote entra em uso sem piscar.
      const art = qc.getQueryData<LoadedArt>(previewKey(wanted));
      if (art) qc.setQueryData(contentKey(id, version), art);
      return reread(qc);
    },
    // O catálogo mudou entre a tela e o clique: a lista é relida, e a pessoa decide pelo que vale agora.
    onError: (error) => { if (error instanceof ApiError && error.status === 409) void qc.invalidateQueries({ queryKey: STORE_KEY }); },
  });
}

export function useRemovePackage() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: (id: string) => api.removePackage(id), onSuccess: () => reread(qc) });
}

// ---- O que um pacote tem

/** As imagens de um pacote, prontas. Um item que não monta fica de fora, e o app segue com o que ele traz. */
export interface LoadedArt {
  skins: ReadonlyMap<string, Skin>;
  mascots: ReadonlyMap<string, MascotSheet>;
}

function blobUrl(mime: string, data: string): string {
  const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
  return URL.createObjectURL(new Blob([bytes], { type: mime }));
}

export function loadArt({ id: pkg, items, files }: PackageContent): LoadedArt {
  const skins = new Map<string, Skin>();
  const mascots = new Map<string, MascotSheet>();
  const urls = new Map(Object.entries(files).filter(([, file]) => file.mime.startsWith("image/")).map(([path, file]) => [path, blobUrl(file.mime, file.data)]));
  for (const item of items) {
    if (item.type === "theme") continue;
    const id = packageItemId(pkg, item.id);
    const prefix = item.path ? `${item.path}/` : "";
    const own = Object.fromEntries([...urls].filter(([path]) => path.startsWith(prefix)).map(([path, url]) => [path.slice(prefix.length), url]));
    try {
      if (item.type === "skin") skins.set(id, buildPackageSkin(id, item.spec as SkinSpec, own));
      else {
        const spec = item.spec as MascotSpec;
        const url = own[spec.art];
        if (!url) throw new Error(`falta a imagem ${spec.art}`);
        mascots.set(id, buildMascot(id, spec, url));
      }
    } catch (error) {
      console.warn(`pacote ${pkg}: ${item.id} não monta`, error);
    }
  }
  return { skins, mascots };
}

const needsArt = (items: readonly PackageItem[]) => items.some((item) => item.type !== "theme");
const NO_ART: LoadedArt = { skins: new Map(), mascots: new Map() };

const previewKey = ({ id, sha256 }: PackageRef) => ["package-preview", id, sha256] as const;

/** As imagens de um pacote que se está olhando. O da loja é baixado e conferido pelo daemon, sem instalar; o instalado vem do disco. */
const previewQuery = ({ id, sha256, items, installed }: Pick<PackageView, "id" | "sha256" | "items" | "installed">) => ({
  queryKey: previewKey({ id, sha256 }),
  queryFn: async () => (needsArt(items) ? loadArt(await (installed?.sha256 === sha256 ? api.packageContent(id) : api.tryPackage({ id, sha256 }))) : NO_ART),
  // Os endereços das imagens valem enquanto a janela estiver aberta: montar de novo só gastaria memória.
  staleTime: Infinity, gcTime: Infinity, retry: false,
});

/** Até este tamanho, a prévia do cartão baixa sozinha; um pacote maior espera a pessoa abrir ou experimentar. */
const AUTO_PREVIEW_BYTES = 2 << 20;

export function usePackagePreview(pkg: PackageView, wanted: boolean) {
  return useQuery({ ...previewQuery(pkg), enabled: !pkg.needsApp && (wanted || (pkg.size ?? 0) <= AUTO_PREVIEW_BYTES) });
}

// ---- Usar um pacote

/** As preferências que põem um pacote em uso: o primeiro item de cada tipo. */
export function patchFor(pkg: string, items: readonly PackageItem[]): Partial<UserSettings> {
  const first = (type: PackageItem["type"]) => {
    const item = items.find((item) => item.type === type);
    return item && packageItemId(pkg, item.id);
  };
  const [preset, liveSkin, companion] = [first("theme"), first("skin"), first("mascot")];
  return { ...(preset && { preset }), ...(liveSkin && { liveSkin }), ...(companion && { companion }) };
}

const inUse = (settings: UserSettings) => [settings.preset, settings.liveSkin, settings.companion, ...Object.values(settings.cliMascots)].filter(isPackageItem);
/** Os pacotes que as preferências citam. */
export const packagesInUse = (settings: UserSettings): Set<string> => new Set(inUse(settings).map((id) => packageOf(id)!));

/** O que muda nas preferências para tirar delas os itens que `gone` aponta: cada uma volta ao padrão. Vazio, sem nada a tirar. */
export function patchWithout(settings: UserSettings, gone: (id: string) => boolean): Partial<UserSettings> {
  const lost = (value: string) => isPackageItem(value) && gone(value);
  const mascots = Object.entries(settings.cliMascots);
  return {
    ...(lost(settings.preset) && { preset: DEFAULT_SETTINGS.preset }),
    ...(lost(settings.liveSkin) && { liveSkin: DEFAULT_SETTINGS.liveSkin }),
    ...(lost(settings.companion) && { companion: DEFAULT_SETTINGS.companion }),
    ...(mascots.some(([, mascot]) => lost(mascot)) && { cliMascots: Object.fromEntries(mascots.filter(([, mascot]) => !lost(mascot))) }),
  };
}

/** Um pacote como a loja o mostra: o do catálogo, com o que está instalado, ou um instalado que saiu do catálogo. */
export interface PackageView {
  id: string;
  version: string;
  sha256: string;
  size: number | null;
  name: Localized;
  summary: Localized;
  author: string;
  license: string;
  items: PackageItem[];
  needsApp: string | null;
  installed: InstalledPackage | null;
  update: boolean;
  /** Está no catálogo de agora. */
  listed: boolean;
  /** Alguma preferência aponta para ele. */
  used: boolean;
}

export function packageViews(store: readonly StorePackage[], installed: readonly InstalledPackage[], used: ReadonlySet<string>): PackageView[] {
  const here = new Map(installed.map((pkg) => [pkg.id, pkg]));
  const listed = store.map((pkg): PackageView => ({ ...pkg, needsApp: pkg.needs_app, installed: here.get(pkg.id) ?? null, listed: true, used: used.has(pkg.id) }));
  const known = new Set(store.map((pkg) => pkg.id));
  const others = installed.filter((pkg) => !known.has(pkg.id))
    .map((pkg): PackageView => ({ ...pkg, size: null, needsApp: null, installed: pkg, update: false, listed: false, used: used.has(pkg.id) }));
  return [...listed, ...others];
}

/** O tipo de um pacote é o do primeiro item: é por ele que a loja filtra. */
export const packageType = (pkg: Pick<PackageView, "items">): PackageType => pkg.items[0]!.type;

export interface Trial {
  id: string;
  sha256: string;
  name: Localized;
  items: PackageItem[];
  art: LoadedArt;
}

export interface PackageShell {
  trial: Trial | null;
  /** Mostra um pacote no app inteiro, sem instalar nem gravar nada. */
  start: (pkg: PackageView) => Promise<void>;
  stop: () => void;
}
export const PackageShellContext = createContext<PackageShell>({ trial: null, start: async () => {}, stop: () => {} });
export const usePackageShell = () => useContext(PackageShellContext);

const themesOf = (pkg: string, items: readonly PackageItem[]): (PackageChoice & PackageTheme)[] =>
  items.flatMap((item) => (item.type === "theme" ? [{ id: packageItemId(pkg, item.id), name: item.name, colors: item.colors }] : []));

/**
 * O que o shell faz com os pacotes. Devolve as preferências em vigor (com a prévia, e sem o que não está mais instalado), a arte para o
 * contexto e o controle da prévia. `saved` são as preferências gravadas, que uma prévia nunca muda.
 */
export function usePackageLook(saved: UserSettings) {
  const qc = useQueryClient();
  const { data: list, isPending } = usePackages();
  const [trial, setTrial] = useState<Trial | null>(null);
  const [asked, setAsked] = useState<ReadonlySet<string>>(new Set());
  const need = useCallback((pkg: string) => setAsked((prev) => (prev.has(pkg) ? prev : new Set(prev).add(pkg))), []);
  // Um pacote que a loja retirou para de valer, mas continua ali até a pessoa remover.
  const active = useMemo(() => list?.filter((pkg) => pkg.revoked?.action !== "disable"), [list]);

  const settings = useMemo(() => {
    const known = active && new Set<string>(active.flatMap((pkg) => pkg.items.map((item) => packageItemId(pkg.id, item.id))));
    // Antes de a lista chegar não dá para saber: fica como está, com o tema que o script de abertura pôs.
    const patch = { ...(known && patchWithout(saved, (id) => !known.has(id))), ...(trial && patchFor(trial.id, trial.items)) };
    return Object.keys(patch).length > 0 ? { ...saved, ...patch } : saved;
  }, [saved, active, trial]);

  const using = packagesInUse(settings);
  const wanted = (active ?? []).filter((pkg) => needsArt(pkg.items) && (using.has(pkg.id) || asked.has(pkg.id)));
  const { loaded, waiting } = useQueries({
    queries: wanted.map((pkg) => ({
      queryKey: contentKey(pkg.id, pkg.version),
      queryFn: async () => loadArt(await api.packageContent(pkg.id)),
      staleTime: Infinity, gcTime: Infinity, retry: false,
    })),
    combine: useCallback((results: { data?: LoadedArt; isPending: boolean }[]) => ({
      loaded: results.flatMap((result) => result.data ?? []), waiting: results.some((result) => result.isPending),
    }), []),
  });

  const themes = useMemo(() => (active ?? []).flatMap((pkg) => themesOf(pkg.id, pkg.items)), [active]);
  const art = useMemo((): PackageArt => {
    const all = trial ? [...loaded, trial.art] : loaded;
    const choices = (type: "skin" | "mascot"): PackageChoice[] =>
      (active ?? []).flatMap((pkg) => pkg.items.filter((item) => item.type === type).map((item) => ({ id: packageItemId(pkg.id, item.id), name: item.name })));
    return {
      skins: new Map(all.flatMap((one) => [...one.skins])),
      mascots: new Map(all.flatMap((one) => [...one.mascots])),
      choices: { theme: themes, skin: choices("skin"), mascot: choices("mascot") },
      loading: isPending || waiting,
      need,
    };
  }, [loaded, waiting, isPending, trial, active, themes, need]);
  // Lido pelo registro das Configurações, que não é componente.
  setPackageSkins(art.choices.skin);

  useLayoutEffect(() => {
    if (!list && !trial) return;
    applyPackageThemes(themeCss(trial ? [...themes, ...themesOf(trial.id, trial.items)] : themes));
  }, [list, themes, trial]);
  useEffect(() => {
    if (list) saveBootTheme(themes.find((theme) => theme.id === saved.preset) ?? null);
  }, [list, themes, saved.preset]);

  const start = useCallback(async (pkg: PackageView) => {
    const art = await qc.fetchQuery(previewQuery(pkg));
    setTrial({ id: pkg.id, sha256: pkg.sha256, name: pkg.name, items: pkg.items, art });
  }, [qc]);
  const stop = useCallback(() => setTrial(null), []);
  return { settings, art, shell: useMemo((): PackageShell => ({ trial, start, stop }), [trial, start, stop]) };
}

const CHECK_EVERY_MS = 6 * 60 * 60_000;

/**
 * Quantos pacotes têm versão nova, se a pessoa deixou procurar. Sem nada instalado, a loja nem é consultada. Com a atualização automática,
 * instala cada versão uma vez; a que falhar fica para o botão da loja.
 */
export function usePackageUpdates({ storeCheck, storeAutoUpdate }: UserSettings, online: boolean): number {
  const qc = useQueryClient();
  const some = (usePackages().data?.length ?? 0) > 0;
  const store = useQuery({ ...storeQuery, enabled: storeCheck && online && some, refetchInterval: CHECK_EVERY_MS }).data;
  // Um catálogo novo pode ter retirado algo que está instalado: quem diz é a lista dos instalados.
  const published = store?.generated_at;
  useEffect(() => { if (published) void qc.invalidateQueries({ queryKey: PACKAGES_KEY }); }, [qc, published]);
  const install = useInstallPackage().mutate;
  const tried = useRef(new Set<string>());
  const waiting = store?.packages.filter((pkg) => pkg.update);
  useEffect(() => {
    if (!storeAutoUpdate) return;
    for (const { id, sha256 } of waiting ?? []) {
      if (tried.current.has(sha256)) continue;
      tried.current.add(sha256);
      install({ id, sha256 });
    }
  }, [storeAutoUpdate, waiting, install]);
  return storeCheck && some ? waiting?.length ?? 0 : 0;
}
