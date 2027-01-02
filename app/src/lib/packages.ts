// A loja e os pacotes instalados (ADR 0099). O daemon baixa, confere e guarda; aqui ficam as consultas e o que o shell faz com o que está
// instalado: põe os temas na página, monta visuais, mascotes e ícones e aplica a prévia do Experimentar.
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useMutation, useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, ApiError, type InstalledPackage, type Localized, type PackageContent, type PackageInstall, type PackageItem, type PackagePage, type PackageRef, type StorePackage, type StoreView } from "@/api";
import type { IconChoice, PackageArt, PackageChoice } from "@/lib/package-art";
import { DEFAULT_MASCOT } from "@/lib/companion";
import { classOf, isPackageItem, packageItemId, packageOf, type PackageType } from "@/lib/package-id";
import { applyOwnLook, applyPackageThemes, saveBootTheme, themeCss, type PackageTheme } from "@/lib/package-themes";
import { isMyTheme } from "@/lib/my-themes";
import { PLUGINS_KEY } from "@/lib/plugins";
import { ownLookCss } from "@/lib/theme-look";
import { buildMascot, buildPackageSkin, setPackageSkins, type MascotSheet, type MascotSpec, type Skin, type SkinSpec } from "@/lib/skins";
import { DEFAULT_SETTINGS, isMovedPackage, type UserSettings } from "@/lib/user-settings";
import { WORKFLOWS_KEY } from "@/lib/workflows";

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

/** O que a loja cria ou bloqueia fora da lista dela: o daemon não avisa mudança de conexão nem de skill. */
const OWNED_KEYS = [["connections"], ["skills"], ["presets"], ["projects"], WORKFLOWS_KEY] as const;
const rereadOwned = (qc: QueryClient) => { for (const queryKey of OWNED_KEYS) void qc.invalidateQueries({ queryKey }); };
const reread = (qc: QueryClient) => {
  rereadOwned(qc);
  return Promise.all([PACKAGES_KEY, STORE_KEY, PLUGINS_KEY].map((queryKey) => qc.invalidateQueries({ queryKey })));
};

/** O idioma do que a loja escreve ao instalar. */
export const storeLanguage = (language: string): PackageInstall["language"] => (language.startsWith("pt") ? "pt" : "en");

export function useInstallPackage() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (wanted: PackageInstall) => api.installPackage(wanted),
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

/** O que instalar faria aqui, com os textos inteiros. Lido de novo a cada vez: a pessoa pode ter mudado algo. */
export const packagePlanQuery = (wanted: Omit<PackageInstall, "replace">) => ({
  queryKey: ["package-plan", wanted], queryFn: () => api.planPackage({ ...wanted, replace: [] }), retry: false, staleTime: 0, gcTime: 0,
});

/** `onRemoved` corre antes de a lista ser relida: uma preferência que ainda o citasse o traria de volta (`useMovedMascots`). */
export function useRemovePackage(onRemoved: (id: string) => void) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.removePackage(id),
    onSuccess: (_, id) => {
      onRemoved(id);
      return reread(qc);
    },
  });
}

// ---- O que um pacote tem

/** As imagens de um pacote, prontas. Um item que não monta fica de fora, e o app segue com o que ele traz. */
export interface LoadedArt {
  skins: ReadonlyMap<string, Skin>;
  mascots: ReadonlyMap<string, MascotSheet>;
  icons: ReadonlyMap<string, string>;
}

function blobUrl(mime: string, data: string): string {
  const bytes = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
  return URL.createObjectURL(new Blob([bytes], { type: mime }));
}

export function loadArt({ id: pkg, items, files }: PackageContent): LoadedArt {
  const skins = new Map<string, Skin>();
  const mascots = new Map<string, MascotSheet>();
  const icons = new Map<string, string>();
  const urls = new Map(Object.entries(files).filter(([, file]) => file.mime.startsWith("image/")).map(([path, file]) => [path, blobUrl(file.mime, file.data)]));
  for (const item of items) {
    if (item.type !== "skin" && item.type !== "mascot" && item.type !== "icon") continue;
    const id = packageItemId(pkg, item.id);
    const prefix = item.path ? `${item.path}/` : "";
    const own = Object.fromEntries([...urls].filter(([path]) => path.startsWith(prefix)).map(([path, url]) => [path.slice(prefix.length), url]));
    try {
      if (item.type === "skin") skins.set(id, buildPackageSkin(id, item.spec as SkinSpec, own));
      else if (item.type === "icon") {
        const url = own[item.art];
        if (!url) throw new Error(`falta a imagem ${item.art}`);
        icons.set(id, url);
      } else {
        const spec = item.spec as MascotSpec;
        const url = own[spec.art];
        if (!url) throw new Error(`falta a imagem ${spec.art}`);
        mascots.set(id, buildMascot(id, spec, url));
      }
    } catch (error) {
      console.warn(`pacote ${pkg}: ${item.id} não monta`, error);
    }
  }
  return { skins, mascots, icons };
}

const needsArt = (items: readonly PackageItem[]) => items.some((item) => item.type === "skin" || item.type === "mascot" || item.type === "icon");
const NO_ART: LoadedArt = { skins: new Map(), mascots: new Map(), icons: new Map() };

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
  const [preset, liveSkin, companion, appIcon] = [first("theme"), first("skin"), first("mascot"), first("icon")];
  return { ...(preset && { preset }), ...(liveSkin && { liveSkin }), ...(companion && { companion }), ...(appIcon && { appIcon }) };
}

const inUse = (settings: UserSettings) => [settings.preset, settings.codeColors, settings.terminalColors, settings.chartColors, settings.liveSkin, settings.companion, settings.appIcon, ...Object.values(settings.cliMascots)].filter(isPackageItem);
/** Os pacotes que as preferências citam. */
export const packagesInUse = (settings: UserSettings): Set<string> => new Set(inUse(settings).map((id) => packageOf(id)!));

/** O que muda nas preferências para tirar delas os itens que `gone` aponta: cada uma volta ao padrão. Vazio, sem nada a tirar. */
export function patchWithout(settings: UserSettings, gone: (id: string) => boolean): Partial<UserSettings> {
  const lost = (value: string) => isPackageItem(value) && gone(value);
  const mascots = Object.entries(settings.cliMascots);
  return {
    ...(lost(settings.preset) && { preset: DEFAULT_SETTINGS.preset }),
    ...(lost(settings.codeColors) && { codeColors: DEFAULT_SETTINGS.codeColors }),
    ...(lost(settings.terminalColors) && { terminalColors: DEFAULT_SETTINGS.terminalColors }),
    ...(lost(settings.chartColors) && { chartColors: DEFAULT_SETTINGS.chartColors }),
    ...(lost(settings.liveSkin) && { liveSkin: DEFAULT_SETTINGS.liveSkin }),
    ...(lost(settings.companion) && { companion: DEFAULT_SETTINGS.companion }),
    ...(lost(settings.appIcon) && { appIcon: DEFAULT_SETTINGS.appIcon }),
    ...(settings.companionPool.some(lost) && { companionPool: settings.companionPool.filter((mascot) => !lost(mascot)) }),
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
  /** O que a loja conta dele. */
  page: PackagePage | null;
}

export function packageViews(store: readonly StorePackage[], installed: readonly InstalledPackage[], used: ReadonlySet<string>): PackageView[] {
  const here = new Map(installed.map((pkg) => [pkg.id, pkg]));
  const listed = store.map((pkg): PackageView => ({ ...pkg, needsApp: pkg.needs_app, installed: here.get(pkg.id) ?? null, listed: true, used: used.has(pkg.id) }));
  const known = new Set(store.map((pkg) => pkg.id));
  const others = installed.filter((pkg) => !known.has(pkg.id))
    .map((pkg): PackageView => ({ ...pkg, size: null, needsApp: null, installed: pkg, update: false, listed: false, used: used.has(pkg.id), page: null }));
  return [...listed, ...others];
}

/** O plugin de um pacote, que vem sempre sozinho. */
export type PluginItem = Extract<PackageItem, { type: "plugin" }>;
export const pluginItem = ({ items }: Pick<PackageView, "items">): PluginItem | undefined => items.find((item) => item.type === "plugin");

export const hasType = ({ items }: Pick<PackageView, "items">, type: PackageType) => items.some((item) => item.type === type);
/** O tipo que resume um pacote é o do primeiro item. */
export const packageType = (pkg: Pick<PackageView, "items">): PackageType => pkg.items[0]!.type;
export const packageClass = (pkg: Pick<PackageView, "items">) => classOf(packageType(pkg));

/** O servidor MCP de um pacote, que também vem sempre sozinho. */
export type ServerItem = Extract<PackageItem, { type: "connection" }>;
export const serverItem = ({ items }: Pick<PackageView, "items">): ServerItem | undefined => items.find((item) => item.type === "connection");

export interface TrialPart {
  id: string;
  sha256: string;
  name: Localized;
  items: PackageItem[];
  art: LoadedArt;
}
/** O que está em prévia: um pacote, ou os de uma coleção juntos. */
export type Trial = readonly TrialPart[];
export const trialPatch = (trial: Trial): Partial<UserSettings> => Object.assign({}, ...trial.map(({ id, items }) => patchFor(id, items)));

export interface PackageShell {
  trial: Trial | null;
  /** Mostra os pacotes no app inteiro, sem instalar nem gravar nada. */
  start: (list: readonly PackageView[]) => Promise<void>;
  stop: () => void;
}
export const PackageShellContext = createContext<PackageShell>({ trial: null, start: async () => {}, stop: () => {} });
export const usePackageShell = () => useContext(PackageShellContext);

const iconsOf = (pkg: string, items: readonly PackageItem[]): IconChoice[] =>
  items.flatMap((item) => (item.type === "icon" ? [{ id: packageItemId(pkg, item.id), name: item.name, theme: item.theme ? packageItemId(pkg, item.theme) : null }] : []));

const themesOf = (pkg: string, items: readonly PackageItem[]): (PackageChoice & PackageTheme)[] =>
  items.flatMap((item) => (item.type === "theme" ? [{ id: packageItemId(pkg, item.id), name: item.name, colors: item.colors, code: item.code ?? undefined, terminal: item.terminal ?? undefined, style: item.style ?? undefined }] : []));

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
    const waits = known && isPackageItem(saved.companion) && !known.has(saved.companion) && isMovedPackage(packageOf(saved.companion)!);
    const gone = !isMyTheme(saved.preset) || saved.myThemes.some((theme) => theme.id === saved.preset) ? null : { preset: DEFAULT_SETTINGS.preset };
    const patch = {
      // Um tema da pessoa apagado em outra janela.
      ...gone,
      ...(known && patchWithout(saved, (id) => !known.has(id))),
      // O que foi para a loja e ainda não voltou (sem rede, ou com a procura desligada): o companheiro não some.
      ...(waits && { companion: DEFAULT_MASCOT }),
      ...(trial && trialPatch(trial)),
    };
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
    const all = trial ? [...loaded, ...trial.map((part) => part.art)] : loaded;
    const choices = (type: "skin" | "mascot"): PackageChoice[] =>
      (active ?? []).flatMap((pkg) => pkg.items.filter((item) => item.type === type).map((item) => ({ id: packageItemId(pkg.id, item.id), name: item.name })));
    return {
      skins: new Map(all.flatMap((one) => [...one.skins])),
      mascots: new Map(all.flatMap((one) => [...one.mascots])),
      icons: new Map(all.flatMap((one) => [...one.icons])),
      choices: { theme: themes, skin: choices("skin"), mascot: choices("mascot"), icon: (active ?? []).flatMap((pkg) => iconsOf(pkg.id, pkg.items)) },
      loading: isPending || waiting,
      need,
    };
  }, [loaded, waiting, isPending, trial, active, themes, need]);
  // Lido pelo registro das Configurações, que não é componente.
  setPackageSkins(art.choices.skin);

  const shown = useMemo(() => (trial ? [...themes, ...trial.flatMap((part) => themesOf(part.id, part.items))] : themes), [themes, trial]);
  useLayoutEffect(() => {
    if (!list && !trial) return;
    applyPackageThemes(themeCss(shown));
  }, [list, trial, shown]);
  // Os temas da pessoa estão nas preferências: valem sem esperar a lista da loja.
  useLayoutEffect(() => applyOwnLook(ownLookCss(settings, [...settings.myThemes, ...shown])), [settings, shown]);
  useEffect(() => {
    const own = saved.myThemes.find((theme) => theme.id === saved.preset);
    if (list || own) saveBootTheme(own ?? themes.find((theme) => theme.id === saved.preset) ?? null);
  }, [list, themes, saved.preset, saved.myThemes]);

  const start = useCallback(async (list: readonly PackageView[]) => {
    setTrial(await Promise.all(list.map(async (pkg) => ({ id: pkg.id, sha256: pkg.sha256, name: pkg.name, items: pkg.items, art: await qc.fetchQuery(previewQuery(pkg)) }))));
  }, [qc]);
  const stop = useCallback(() => setTrial(null), []);
  return { settings, art, shell: useMemo((): PackageShell => ({ trial, start, stop }), [trial, start, stop]) };
}

/**
 * Instala os mascotes que vinham com o app e a pessoa já usava, para ela não ficar sem. Uma tentativa por pacote a cada abertura; sem rede,
 * fica para a próxima. `saved` são as preferências gravadas: uma prévia não instala nada.
 */
export function useMovedMascots(saved: UserSettings, online: boolean) {
  const { data: here } = usePackages();
  const missing = [...packagesInUse(saved)].filter((pkg) => isMovedPackage(pkg) && here && !here.some((other) => other.id === pkg));
  const store = useQuery({ ...storeQuery, enabled: online && saved.storeCheck && missing.length > 0 }).data;
  const install = useInstallPackage().mutate;
  const language = storeLanguage(useTranslation().i18n.language);
  const tried = useRef(new Set<string>());
  useEffect(() => {
    for (const { id, sha256, needs_app } of store?.packages ?? []) {
      if (needs_app || !missing.includes(id) || tried.current.has(id)) continue;
      tried.current.add(id);
      install({ id, sha256, language, replace: [] });
    }
  });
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
  useEffect(() => {
    if (!published) return;
    void qc.invalidateQueries({ queryKey: PACKAGES_KEY });
    rereadOwned(qc);
  }, [qc, published]);
  const install = useInstallPackage().mutate;
  const language = storeLanguage(useTranslation().i18n.language);
  const tried = useRef(new Set<string>());
  const waiting = store?.packages.filter((pkg) => pkg.update);
  useEffect(() => {
    if (!storeAutoUpdate) return;
    // O resto executa código ou instrui os agents: a versão nova só entra depois de a pessoa ler.
    for (const { id, sha256 } of waiting?.filter((pkg) => packageClass(pkg) === "look") ?? []) {
      if (tried.current.has(sha256)) continue;
      tried.current.add(sha256);
      install({ id, sha256, language, replace: [] });
    }
  }, [storeAutoUpdate, waiting, install, language]);
  return storeCheck && some ? waiting?.length ?? 0 : 0;
}
