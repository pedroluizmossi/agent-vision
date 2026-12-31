import { useTranslation } from "react-i18next";
import type { Featured } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { dayMonth } from "@/lib/format";
import { localized, type PackageView } from "@/lib/packages";
import { newest, type CollectionView } from "@/lib/store-page";
import { CollectionCard } from "./CollectionCard";
import { QuickAction } from "./PackageCard";
import { useTypeLine } from "./PackageContents";
import { PackageCover } from "./PackageCover";

const NEWS = 6;

function FeaturedCard({ one, pkg, large, onOpen }: { one: Featured; pkg: PackageView; large: boolean; onOpen: () => void }) {
  const { t, i18n } = useTranslation();
  const typeLine = useTypeLine();
  const name = localized(pkg.name, i18n.language);
  const title = one.title ? localized(one.title, i18n.language) : name;
  const open = t("store.open", { name });
  return (
    <article aria-label={title} className="border-line flex min-w-0 flex-col overflow-hidden rounded-lg border bg-[var(--av-surface)]">
      <PlainButton aria-label={open} title={open} onClick={onOpen} className={`border-line relative block cursor-pointer border-b ${large ? "aspect-[15/8] max-h-80" : "min-h-28 flex-1"}`}>
        <span className="absolute inset-0"><PackageCover pkg={pkg} size={large ? "page" : "card"} /></span>
      </PlainButton>
      <div className={`flex flex-wrap items-center justify-between gap-3 p-4 ${large ? "flex-1" : ""}`}>
        <div className="min-w-0 flex-[1_1_14rem]">
          {large && <p className="text-muted-fg text-xs">{name} · {typeLine(pkg)}</p>}
          <h3 className={large ? "text-lg font-semibold" : "text-sm font-semibold"}>{title}</h3>
          <p className="text-muted-fg text-sm">{localized(one.text ?? pkg.summary, i18n.language)}</p>
        </div>
        <QuickAction pkg={pkg} />
      </div>
    </article>
  );
}

export function CollectionList({ collections, onOpen }: { collections: readonly CollectionView[]; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  if (collections.length === 0) return null;
  return (
    <section aria-label={t("store.tab.collections")} className="@container">
      <h2 className="font-semibold">{t("store.tab.collections")}</h2>
      <p className="text-muted-fg mb-3 text-sm">{t("store.collection.intro")}</p>
      <ul aria-label={t("store.tab.collections")} className="grid gap-4 @md:grid-cols-2 @4xl:grid-cols-4">{collections.map((one) => <CollectionCard key={one.id} collection={one} onOpen={() => onOpen(one.id)} />)}</ul>
    </section>
  );
}

/** O começo do Descobrir, antes da lista inteira: os destaques, as coleções e o que chegou por último. */
export function StoreHome({ list, featured, collections, onItem, onCollection }: {
  list: readonly PackageView[];
  featured: readonly Featured[];
  collections: readonly CollectionView[];
  onItem: (id: string) => void;
  onCollection: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const typeLine = useTypeLine();
  const shown = featured.flatMap((one) => { const pkg = list.find((other) => other.id === one.id); return pkg ? [{ one, pkg }] : []; });
  const [first, ...rest] = shown;
  const news = newest(list, NEWS);
  return (
    <>
      {first && (
        <section aria-label={t("store.featured")} className="grid gap-4 [grid-template-columns:repeat(auto-fit,minmax(min(22rem,100%),1fr))]">
          <FeaturedCard {...first} large onOpen={() => onItem(first.pkg.id)} />
          {rest.length > 0 && <div className="grid min-w-0 auto-rows-fr gap-4">{rest.map((one) => <FeaturedCard key={one.pkg.id} {...one} large={false} onOpen={() => onItem(one.pkg.id)} />)}</div>}
        </section>
      )}
      <CollectionList collections={collections} onOpen={onCollection} />
      {news.length > 0 && (
        <section aria-label={t("store.news")}>
          <h2 className="mb-3 font-semibold">{t("store.news")}</h2>
          <ul className="border-line grid gap-x-6 border-t [grid-template-columns:repeat(auto-fill,minmax(min(20rem,100%),1fr))]">
            {news.map((pkg) => {
              const { date } = pkg.page!.changes[0]!;
              const label = pkg.update ? "store.newsUpdate" : pkg.page!.changes.length > 1 ? "store.newsVersion" : "store.newsNew";
              return (
                <li key={pkg.id} className="border-line border-b">
                  <PlainButton onClick={() => onItem(pkg.id)} className="hover:bg-muted flex w-full cursor-pointer items-center gap-3 py-2.5 text-start text-sm">
                    <span className="border-line block h-12 w-20 shrink-0 overflow-hidden rounded-sm border"><PackageCover pkg={pkg} size="thumb" /></span>
                    <span className="min-w-0"><span className="block truncate font-medium">{localized(pkg.name, i18n.language)}</span>
                      <span className="text-muted-fg block text-xs">{typeLine(pkg)} · {t(label, { version: pkg.version, date: dayMonth(`${date}T12:00:00`) })}</span></span>
                  </PlainButton>
                </li>
              );
            })}
          </ul>
        </section>
      )}
    </>
  );
}
