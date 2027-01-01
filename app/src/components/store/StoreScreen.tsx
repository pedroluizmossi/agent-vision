import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowLeftIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { toast } from "@ui-sdk/react/toast";
import type { StoreView } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { dateTime } from "@/lib/format";
import { STORE_GROUP_IDS, storeGroup } from "@/lib/package-id";
import { localized, packagesInUse, packageViews, usePackages, usePackageShell, useRefreshStore, useStore, type PackageView } from "@/lib/packages";
import { useUserSettings } from "@/lib/settings-context";
import { collectionViews, inCollection } from "@/lib/store-page";
import type { StoreSearch, StoreType } from "@/router-search";
import { CollectionPage } from "./CollectionPage";
import { InstalledRow, PackageCard } from "./PackageCard";
import { PackagePage } from "./PackagePage";
import { CollectionList, StoreHome } from "./StoreHome";

/** Por que a lista está vazia ou velha, em palavras. `null` com a loja em dia. */
function Status({ store }: { store: StoreView }) {
  const { t } = useTranslation();
  if (store.state !== "ready") return <p role="status" className="text-muted-fg text-sm">{t(`store.state.${store.state}`)}</p>;
  if (!store.error) return null;
  return (
    <p role="status" className="text-muted-fg text-sm" title={store.error}>
      {store.generated_at ? t("store.stale", { date: dateTime(store.generated_at) }) : t("store.unreachable", { reason: store.error })}
    </p>
  );
}

/** Sem acento nem maiúscula: `memoria` acha "memória". */
const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

const TABS = ["discover", "collections", "installed"] as const;

/** Guarda a rolagem da lista enquanto a pessoa olha uma página, que sempre abre do começo. */
function useScrollPlace(view: string, page: boolean) {
  const ref = useRef<HTMLElement>(null);
  const places = useRef(new Map<string, number>());
  useLayoutEffect(() => { if (ref.current) ref.current.scrollTop = page ? 0 : places.current.get(view) ?? 0; }, [view, page]);
  return { ref, onScroll: () => { if (ref.current && !page) places.current.set(view, ref.current.scrollTop); } };
}

/**
 * `#/store`: a loja. Descobrir mostra o catálogo; Coleções, os pacotes que combinam; Instalados, o que está aqui, com ou sem internet. A
 * aba, o tipo e a página aberta ficam na URL, para o voltar do navegador valer e as Configurações levarem direto a um tipo.
 */
export function StoreScreen({ tab = "discover", type = "all", collection, item, onNavigate }: StoreSearch & { onNavigate: (next: StoreSearch) => void }) {
  const { t, i18n } = useTranslation();
  const [search, setSearch] = useState("");
  const store = useStore();
  const refresh = useRefreshStore();
  const installed = usePackages();
  const { trial } = usePackageShell();
  const used = packagesInUse(useUserSettings());
  // Em prévia, a preferência em vigor é a do pacote, mas ele não foi escolhido.
  for (const part of trial ?? []) used.delete(part.id);
  const all = packageViews(store.data?.packages ?? [], installed.data ?? [], used);
  const collections = collectionViews(store.data?.collections ?? [], all);
  const words = plain(search).split(/\s+/).filter(Boolean);
  const inType = (pkg: PackageView, wanted: StoreType) => wanted === "all" || pkg.items.some((one) => storeGroup(one.type) === wanted);
  // Todas as palavras, em qualquer ordem, também no tipo: "tema neve" acha o tema Neve.
  const found = (pkg: PackageView) => {
    const text = plain([localized(pkg.name, i18n.language), localized(pkg.summary, i18n.language), pkg.author, pkg.id, ...pkg.items.map((one) => t(`store.type.${one.type}`))].join(" "));
    return words.every((word) => text.includes(word));
  };
  const listed = all.filter((pkg) => pkg.listed && inType(pkg, type) && found(pkg));
  const here = all.filter((pkg) => pkg.installed);
  const updates = here.filter((pkg) => pkg.update).length;
  // Só os tipos que a loja tem agora, e o da URL.
  const types = STORE_GROUP_IDS.filter((group) => group === type || all.some((pkg) => pkg.listed && inType(pkg, group)));

  const openItem = item === undefined ? undefined : all.find((pkg) => pkg.id === item);
  const openCollection = collection === undefined ? undefined : collections.find((one) => one.id === collection);
  const showItem = (id: string) => onNavigate({ tab, type, collection: openCollection?.id, item: id });
  const showCollection = (id: string) => onNavigate({ tab, type, collection: id });
  const scroll = useScrollPlace(tab, !!openItem || !!openCollection);
  const back = openItem && openCollection ? { name: localized(openCollection.name, i18n.language), go: () => showCollection(openCollection.id) } : { name: t("nav.store"), go: () => onNavigate({ tab, type }) };
  const curated = type === "all" && words.length === 0;

  return (
    <section {...scroll} className="flex min-h-0 flex-1 flex-col overflow-y-auto px-4 py-6 md:px-8">
      <div className="mx-auto flex w-full max-w-7xl flex-col gap-4">
        {openItem || openCollection ? <>
          <PlainButton className="text-muted-fg hover:text-fg flex w-fit cursor-pointer items-center gap-1.5 text-sm" aria-label={t("store.back", { name: back.name })} onClick={back.go}><ArrowLeftIcon aria-hidden className="size-4" /> {back.name}</PlainButton>
          {openItem
            ? <PackagePage key={openItem.id} pkg={openItem} collections={inCollection(collections, openItem.id)} onCollection={showCollection} />
            : <CollectionPage key={openCollection!.id} collection={openCollection!} onOpen={showItem} />}
        </> : <>
          <header className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 flex-[1_1_24rem]">
              <h1 className="text-xl font-semibold">{t("nav.store")}</h1>
              <p className="text-muted-fg max-w-3xl text-sm">{t("store.subtitle")}</p>
            </div>
            <div className="flex max-w-full gap-2">
              <Input type="search" aria-label={t("store.search")} placeholder={t("store.search")} value={search} className="w-64 min-w-0"
                onChange={(event) => { setSearch(event.target.value); if (event.target.value && tab !== "discover") onNavigate({ type }); }} />
              <Button aria-label={t("store.refresh")} title={t("store.refresh")} disabled={refresh.isPending || store.isFetching} onClick={() => refresh.mutate(undefined, { onError: (error) => toast.error(t("store.unreachable", { reason: error.message })) })}>
                <RefreshCwIcon aria-hidden className={cx("size-4", refresh.isPending && "animate-spin motion-reduce:animate-none")} />
              </Button>
            </div>
          </header>
          <Tabs value={tab} onValueChange={(value) => TABS.includes(value as never) && onNavigate({ tab: value as StoreSearch["tab"] })} className="flex flex-col gap-4">
            <TabsList aria-label={t("nav.store")} className="shrink-0">
              {TABS.map((one) => {
                const count = one === "installed" ? here.length : one === "collections" ? collections.length : 0;
                return <TabsTab key={one} value={one}>{t(`store.tab.${one}`)}{count > 0 && <span className="text-muted-fg ms-1.5 tabular-nums">{count}</span>}</TabsTab>;
              })}
            </TabsList>
            <TabsPanel value="discover" className="flex flex-col gap-6">
              <SegmentedControl aria-label={t("store.filter")} value={type} onValueChange={(value) => value && onNavigate({ tab, type: value as StoreType })} className="w-fit max-w-full flex-wrap text-sm">
                <SegmentedControlIndicator />
                {(["all", ...types] as const).map((value) => <SegmentedControlItem key={value} value={value}>{t(`store.types.${value}`)}</SegmentedControlItem>)}
              </SegmentedControl>
              {store.data && <Status store={store.data} />}
              {store.isLoadingError ? <p role="alert" className="text-failed text-sm">{store.error.message}</p>
                : store.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>
                : <>
                  {curated && <StoreHome list={listed} featured={store.data.featured ?? []} collections={collections} onItem={showItem} onCollection={showCollection} />}
                  {listed.length > 0 ? (
                    <section>
                      <h2 className="mb-3 font-semibold">{t(words.length > 0 ? "store.results" : curated ? "store.everything" : `store.types.${type}`)}</h2>
                      <ul aria-label={t("store.tab.discover")} className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(min(14rem,100%),1fr))]">
                        {listed.map((pkg) => <PackageCard key={pkg.id} pkg={pkg} onOpen={() => showItem(pkg.id)} />)}
                      </ul>
                    </section>
                  ) : all.some((pkg) => pkg.listed) && <p className="text-muted-fg text-sm">{t("store.noMatch")}</p>}
                </>}
            </TabsPanel>
            <TabsPanel value="collections" className="flex flex-col gap-4">
              {store.data && <Status store={store.data} />}
              {store.isLoadingError ? <p role="alert" className="text-failed text-sm">{store.error.message}</p>
                : store.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>
                : collections.length > 0 ? <CollectionList collections={collections} onOpen={showCollection} /> : <p className="text-muted-fg text-sm">{t("store.collection.none")}</p>}
            </TabsPanel>
            <TabsPanel value="installed" className="flex flex-col gap-4">
              {updates > 0 && <p role="status" className="text-sm">{t("store.updates", { count: updates })}</p>}
              {installed.isLoadingError ? <p role="alert" className="text-failed text-sm">{installed.error.message}</p>
                : installed.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>
                : here.length > 0 ? <ul aria-label={t("store.tab.installed")} className="border-line divide-line divide-y rounded-lg border">{here.map((pkg) => <InstalledRow key={pkg.id} pkg={pkg} onOpen={() => showItem(pkg.id)} />)}</ul>
                : <p className="text-muted-fg text-sm">{t("store.nothingInstalled")}</p>}
            </TabsPanel>
          </Tabs>
        </>}
      </div>
    </section>
  );
}
