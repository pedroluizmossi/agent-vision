// A vitrine da loja (ADR 0102): os textos, as imagens e as coleções que vêm no catálogo. Ela só informa; o que um pacote pede e faz sai
// dos itens dele.
import { useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Collection, type PackagePage, type PageChange, type PageShot } from "@/api";
import { currentAppearance, subscribeAppearance } from "@/lib/appearance";
import { packageClass, pluginItem, type PackageView, type PluginItem } from "@/lib/packages";

const scheme = () => (currentAppearance().startsWith("dark") ? "dark" : "light");

/** A imagem no modo em que o app está, como endereço pronto para o `<img>`. */
export function useShot(shot: PageShot | undefined) {
  const mode = useSyncExternalStore(subscribeAppearance, scheme);
  const sha256 = shot?.[mode].sha256;
  return useQuery({
    queryKey: ["store-image", sha256],
    queryFn: async () => URL.createObjectURL(await api.storeImage(sha256!)),
    enabled: !!sha256,
    // O endereço da imagem é o resumo dela: nunca muda, e fazer outro só gastaria memória.
    staleTime: Infinity, gcTime: Infinity, retry: false,
  });
}

const numbers = (version: string) => version.split(/[.+-]/, 3).map(Number);
/** Se `a` é uma versão maior que `b`. Os pacotes só têm três números. */
export function isNewer(a: string, b: string): boolean {
  const [left, right] = [numbers(a), numbers(b)];
  const at = left.findIndex((part, i) => part !== right[i]);
  return at >= 0 && left[at]! > (right[at] ?? 0);
}

/** O que mudou desde a versão que está aqui, da mais nova para a mais antiga. */
export const changesSince = (page: PackagePage | null, version: string): PageChange[] => page?.changes.filter((change) => isNewer(change.version, version)) ?? [];

/** Os pacotes que mudaram por último. O que tem atualização para quem está olhando vem antes. */
export function newest(list: readonly PackageView[], most: number): PackageView[] {
  const date = (pkg: PackageView) => pkg.page?.changes[0]?.date ?? "";
  return list.filter((pkg) => date(pkg)).sort((a, b) => Number(b.update) - Number(a.update) || date(b).localeCompare(date(a))).slice(0, most);
}

/** Uma coleção com os pacotes que a loja mostra agora. */
export interface CollectionView extends Omit<Collection, "packages"> {
  packages: { pkg: PackageView; why: Collection["packages"][number]["why"] }[];
}

export const collectionViews = (collections: readonly Collection[], all: readonly PackageView[]): CollectionView[] =>
  collections.map((one) => ({ ...one, packages: one.packages.flatMap(({ id, why }) => { const pkg = all.find((other) => other.id === id); return pkg ? [{ pkg, why }] : []; }) }))
    .filter((one) => one.packages.length > 1);

export const inCollection = (list: readonly CollectionView[], id: string) => list.filter((one) => one.packages.some(({ pkg }) => pkg.id === id));

/**
 * Se dá para experimentar tudo junto, sem ler nada antes: só muda a aparência, e dois pacotes não disputam o mesmo lugar. Seis ícones são
 * alternativas: a pessoa instala os seis e escolhe um.
 */
export function fitTogether(list: readonly PackageView[]): boolean {
  const types = list.flatMap((pkg) => [...new Set(pkg.items.map((item) => item.type))]);
  return list.length > 0 && list.every((pkg) => packageClass(pkg) === "look") && new Set(types).size === types.length;
}

/** O que a versão nova de um plugin pede e a daqui não pedia. `null` se ela pede o mesmo, ou menos. */
export function newAsks(pkg: PackageView): { network: boolean; scopes: string[]; command: boolean; autonomy: boolean } | null {
  const [next, now]: (PluginItem | undefined)[] = [pluginItem(pkg), pkg.installed ? pluginItem(pkg.installed) : undefined];
  if (!next || !now) return null;
  const more = {
    network: next.asks.network && !now.asks.network,
    scopes: next.asks.scopes.filter((scope) => !now.asks.scopes.includes(scope)),
    command: next.asks.command.join("\0") !== now.asks.command.join("\0"),
    autonomy: next.asks.max_autonomy === "full" && now.asks.max_autonomy !== "full",
  };
  return more.network || more.scopes.length > 0 || more.command || more.autonomy ? more : null;
}
