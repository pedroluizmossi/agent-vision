import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import { ActionButton } from "@/components/ActionButton";
import { PlainButton } from "@/components/PlainButton";
import { localized, packageType, type PackageView } from "@/lib/packages";
import { PackagePreview } from "./PackagePreview";

/** O que dá para fazer com o pacote agora. Cada botão só aparece quando se aplica. */
export function PackageActions({ pkg }: { pkg: PackageView }) {
  const { t } = useTranslation();
  const target = { kind: "package" as const, pkg };
  return (
    <div className="flex flex-wrap items-center gap-2">
      <ActionButton id="packages.try" target={target} />
      <ActionButton id="packages.update" target={target} />
      <ActionButton id="packages.install" target={target} />
      <ActionButton id="packages.use" target={target} />
      {pkg.used && <span className="text-muted-fg text-sm">{t("store.used")}</span>}
      <ActionButton id="packages.remove" target={target} variant="ghost" iconOnly className="ms-auto" />
    </div>
  );
}

/** Por que o pacote não pode ser instalado, ou por que a loja o tirou do ar. */
export function PackageNotice({ pkg }: { pkg: PackageView }) {
  const { t, i18n } = useTranslation();
  const revoked = pkg.installed?.revoked;
  const text = revoked ? t(`store.revoked.${revoked.action}`, { reason: localized(revoked.reason, i18n.language) })
    : pkg.needsApp ? t("store.needsApp", { version: pkg.needsApp })
    : pkg.installed && !pkg.listed ? t("store.unlisted")
    : null;
  if (!text) return null;
  return <p className="text-muted-fg flex items-start gap-1.5 text-xs"><TriangleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-3.5 shrink-0" /> <span>{text}</span></p>;
}

export function PackageCard({ pkg, onOpen }: { pkg: PackageView; onOpen: () => void }) {
  const { t, i18n } = useTranslation();
  const name = localized(pkg.name, i18n.language);
  return (
    <li aria-label={name} className="border-line flex flex-col overflow-hidden rounded-lg border bg-[var(--av-surface)]">
      <PlainButton aria-label={t("store.open", { name })} title={t("store.open", { name })} onClick={onOpen} className="border-line block cursor-pointer border-b">
        <PackagePreview pkg={pkg} />
      </PlainButton>
      <div className="flex min-w-0 flex-1 flex-col gap-3 p-4">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="truncate text-sm font-semibold" title={name}>{name}</h2>
          <p className="text-muted-fg text-xs">{t(`store.type.${packageType(pkg)}`)} · {pkg.author}</p>
          <p className="text-muted-fg line-clamp-2 text-sm">{localized(pkg.summary, i18n.language)}</p>
        </div>
        <PackageNotice pkg={pkg} />
        <div className="mt-auto"><PackageActions pkg={pkg} /></div>
      </div>
    </li>
  );
}
