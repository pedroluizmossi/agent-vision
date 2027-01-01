import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { toast } from "@ui-sdk/react/toast";
import { PlainButton } from "@/components/PlainButton";
import { localized, packageClass, packageType, usePackageShell, type PackageView } from "@/lib/packages";
import { fitTogether, type CollectionView } from "@/lib/store-page";
import { CollectionInstall } from "./CollectionInstall";
import { PackageNotice, PackageState } from "./PackageCard";
import { useTypeLine } from "./PackageContents";
import { PackageCover } from "./PackageCover";
import { PageTitle } from "./PageTitle";

const KINDS = ["texts", "plugins", "servers", "looks"] as const;
/** O que a pessoa vai ler ou aprovar de um pacote. */
const kindOf = (pkg: PackageView): (typeof KINDS)[number] => {
  const kind = packageClass(pkg);
  return kind === "plugin" ? "plugins" : kind === "look" ? "looks" : packageType(pkg) === "connection" ? "servers" : "texts";
};

/** Uma coleção: por que cada pacote está ali, e tudo o que falta de uma vez. */
export function CollectionPage({ collection, onOpen }: { collection: CollectionView; onOpen: (id: string) => void }) {
  const { t, i18n } = useTranslation();
  const { start } = usePackageShell();
  const typeLine = useTypeLine();
  const [out, setOut] = useState<ReadonlySet<string>>(new Set());
  const [installing, setInstalling] = useState<readonly PackageView[]>();
  const [loading, setLoading] = useState(false);
  const missing = collection.packages.map(({ pkg }) => pkg).filter((pkg) => !pkg.installed && !pkg.needsApp);
  const chosen = missing.filter((pkg) => !out.has(pkg.id));
  const looks = fitTogether(chosen);
  const toggle = (id: string, on: boolean) => setOut((prev) => { const next = new Set(prev); if (on) next.delete(id); else next.add(id); return next; });
  const act = () => {
    if (!looks) return setInstalling(chosen);
    setLoading(true);
    void start(chosen).catch((error: unknown) => toast.error(t("store.failed", { name: localized(collection.name, i18n.language) }), { description: error instanceof Error ? error.message : String(error) }))
      .finally(() => setLoading(false));
  };
  const label = missing.length === 0 ? t("store.collection.allInstalled") : chosen.length === 0 ? t("store.collection.pickOne")
    : t(looks ? "store.collection.try" : "store.collection.install", { count: chosen.length });
  return (
    <>
      <div className="border-line bg-line flex h-44 gap-px overflow-hidden rounded-md border max-sm:h-28">
        {collection.packages.slice(0, 4).map(({ pkg }) => <span key={pkg.id} className="block min-w-0 flex-1 overflow-hidden"><PackageCover pkg={pkg} /></span>)}
      </div>
      <div className="flex flex-wrap gap-6">
        <div className="min-w-0 flex-[999_1_32rem]">
          <PageTitle>{localized(collection.name, i18n.language)}</PageTitle>
          <p className="mt-1 mb-4 max-w-2xl text-sm leading-relaxed">{localized(collection.about, i18n.language)}</p>
          <ul aria-label={localized(collection.name, i18n.language)} className="border-line divide-line divide-y rounded-lg border">
            {collection.packages.map(({ pkg, why }) => {
              const name = localized(pkg.name, i18n.language);
              const here = pkg.installed !== null;
              const open = t("store.open", { name });
              return (
                <li key={pkg.id} aria-label={name} className="flex items-center gap-3 p-3">
                  <Checkbox aria-label={t("store.collection.include", { name })} checked={here || (!pkg.needsApp && !out.has(pkg.id))} disabled={here || !!pkg.needsApp || missing.length === 0}
                    onCheckedChange={(on) => toggle(pkg.id, on === true)}><CheckboxIndicator /></Checkbox>
                  <PlainButton aria-label={open} title={open} onClick={() => onOpen(pkg.id)} className="border-line block h-16 w-28 shrink-0 cursor-pointer overflow-hidden rounded-sm border max-sm:w-20"><PackageCover pkg={pkg} size="thumb" /></PlainButton>
                  <div className="flex min-w-0 flex-col gap-1">
                    <p className="flex flex-wrap items-center gap-x-2 text-sm"><span className="font-semibold">{name}</span>
                      <span className="text-muted-fg text-xs">{[typeLine(pkg), here && t("store.collection.hereOne")].filter(Boolean).join(" · ")}</span><PackageState pkg={pkg} /></p>
                    <p className="text-muted-fg text-sm">{localized(why, i18n.language)}</p>
                    <PackageNotice pkg={pkg} />
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
        <aside className="min-w-0 flex-[1_1_17rem]">
          <div className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
            <Button disabled={chosen.length === 0 || loading} onClick={act} className={chosen.length > 0 ? "bg-primary text-primary-fg border-primary" : undefined}>{label}</Button>
            {chosen.length > 0 && (
              <ul className="ms-4 flex list-disc flex-col gap-1">
                {KINDS.flatMap((kind) => { const count = chosen.filter((pkg) => kindOf(pkg) === kind).length; return count > 0 ? [<li key={kind}>{t(`store.collection.${kind}`, { count })}</li>] : []; })}
              </ul>
            )}
            <p className="text-muted-fg">{t("store.collection.alone")}</p>
          </div>
        </aside>
      </div>
      {installing && <CollectionInstall packages={installing} onClose={() => setInstalling(undefined)} />}
    </>
  );
}
