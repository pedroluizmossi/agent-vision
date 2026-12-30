import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import type { StoreView } from "@/api";
import { AreaPage } from "@/components/bots/BotsArea";
import { cx } from "@/lib/cx";
import { dateTime } from "@/lib/format";
import { PACKAGE_TYPES } from "@/lib/package-id";
import { localized, packagesInUse, packageType, packageViews, usePackages, usePackageShell, useRefreshStore, useStore, type PackageView } from "@/lib/packages";
import { useUserSettings } from "@/lib/settings-context";
import type { StoreSearch, StoreType } from "@/router-search";
import { OfficialPlugins } from "./OfficialPlugins";
import { PackageCard } from "./PackageCard";
import { PackageDetail } from "./PackageDetail";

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

function PackageGrid({ label, list, onOpen }: { label: string; list: readonly PackageView[]; onOpen: (id: string) => void }) {
  return (
    <ul aria-label={label} className="grid gap-4 [grid-template-columns:repeat(auto-fill,minmax(min(20rem,100%),1fr))]">
      {list.map((pkg) => <PackageCard key={pkg.id} pkg={pkg} onOpen={() => onOpen(pkg.id)} />)}
    </ul>
  );
}

/**
 * `#/store`: a loja. Descobrir mostra o catálogo e os plugins oficiais; Instalados, o que está aqui, com ou sem internet. A aba, o tipo e o
 * pacote aberto ficam na URL, para as Configurações levarem direto a um deles.
 */
export function StoreScreen({ tab = "discover", type = "all", item, onNavigate }: StoreSearch & { onNavigate: (next: StoreSearch) => void }) {
  const { t, i18n } = useTranslation();
  const [search, setSearch] = useState("");
  const store = useStore();
  const refresh = useRefreshStore();
  const installed = usePackages();
  const { trial } = usePackageShell();
  const settings = useUserSettings();
  const used = packagesInUse(settings);
  // Em prévia, a preferência em vigor é a do pacote, mas ele não foi escolhido.
  if (trial) used.delete(trial.id);
  const all = packageViews(store.data?.packages ?? [], installed.data ?? [], used);
  const words = search.trim().toLowerCase();
  const matches = (pkg: PackageView) => (type === "all" || packageType(pkg) === type)
    && `${localized(pkg.name, i18n.language)} ${localized(pkg.summary, i18n.language)} ${pkg.author} ${pkg.id}`.toLowerCase().includes(words);
  const listed = all.filter((pkg) => pkg.listed && matches(pkg));
  const here = all.filter((pkg) => pkg.installed);
  const open = item === undefined ? undefined : all.find((pkg) => pkg.id === item);
  const show = (id?: string) => onNavigate({ tab, type, item: id });
  // Experimentar mostra o app inteiro: o detalhe sai da frente, e não volta quando a prévia acaba.
  useEffect(() => { if (item !== undefined && trial?.id === item) onNavigate({ tab, type }); });
  const updates = here.filter((pkg) => pkg.update).length;

  return (
    <AreaPage
      title={t("nav.store")}
      subtitle={t("store.subtitle")}
      actions={(
        <Button aria-label={t("store.refresh")} title={t("store.refresh")} disabled={refresh.isPending || store.isFetching} onClick={() => refresh.mutate()}>
          <RefreshCwIcon aria-hidden className={cx("size-4", refresh.isPending && "animate-spin motion-reduce:animate-none")} />
        </Button>
      )}
    >
      <Tabs value={tab} onValueChange={(value) => (value === "discover" || value === "installed") && onNavigate({ tab: value })} className="flex flex-col gap-4">
        <TabsList aria-label={t("nav.store")} className="shrink-0">
          <TabsTab value="discover">{t("store.tab.discover")}</TabsTab>
          <TabsTab value="installed">{t("store.tab.installed")}{here.length > 0 && <span className="text-muted-fg ms-1.5 tabular-nums">{here.length}</span>}</TabsTab>
        </TabsList>
        <TabsPanel value="discover" className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center gap-3">
            <SegmentedControl aria-label={t("store.filter")} value={type} onValueChange={(value) => value && onNavigate({ tab, type: value as StoreType })} className="flex-wrap text-sm">
              <SegmentedControlIndicator />
              {(["all", ...PACKAGE_TYPES, "plugin"] as const).map((value) => <SegmentedControlItem key={value} value={value}>{t(`store.types.${value}`)}</SegmentedControlItem>)}
            </SegmentedControl>
            <Input type="search" aria-label={t("store.search")} placeholder={t("store.search")} value={search} onChange={(event) => setSearch(event.target.value)} className="w-64 max-w-full" />
          </div>
          {type !== "plugin" && <>
            {store.data && <Status store={store.data} />}
            {store.isError ? <p role="alert" className="text-failed text-sm">{store.error.message}</p>
              : store.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>
              : listed.length > 0 ? <PackageGrid label={t("store.tab.discover")} list={listed} onOpen={show} />
              : all.some((pkg) => pkg.listed) && <p className="text-muted-fg text-sm">{t("store.noMatch")}</p>}
          </>}
          {(type === "all" || type === "plugin") && <OfficialPlugins search={search} />}
        </TabsPanel>
        <TabsPanel value="installed" className="flex flex-col gap-4">
          {updates > 0 && <p role="status" className="text-sm">{t("store.updates", { count: updates })}</p>}
          {installed.isError ? <p role="alert" className="text-failed text-sm">{installed.error.message}</p>
            : installed.isPending ? <p role="status" className="av-shimmer text-muted-fg text-sm">{t("store.loading")}</p>
            : here.length > 0 ? <PackageGrid label={t("store.tab.installed")} list={here} onOpen={show} />
            : <p className="text-muted-fg text-sm">{t("store.nothingInstalled")}</p>}
        </TabsPanel>
      </Tabs>
      {open && <PackageDetail pkg={open} onClose={() => show()} />}
    </AreaPage>
  );
}
