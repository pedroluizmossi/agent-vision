import { useTranslation } from "react-i18next";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { bytes, dateTime } from "@/lib/format";
import { localized, packageType, type PackageView } from "@/lib/packages";
import { PackageActions, PackageNotice } from "./PackageCard";
import { PackagePreview } from "./PackagePreview";

/** Um pacote de perto: a prévia grande, quem fez, com que licença e o que ele muda. */
export function PackageDetail({ pkg, onClose }: { pkg: PackageView; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const facts: [string, string][] = [
    [t("store.fact.type"), t(`store.type.${packageType(pkg)}`)],
    [t("store.fact.version"), pkg.update && pkg.installed ? t("store.versionUpdate", { from: pkg.installed.version, to: pkg.version }) : pkg.version],
    [t("store.fact.author"), pkg.author],
    [t("store.fact.license"), pkg.license],
    ...(pkg.size == null ? [] : [[t("store.fact.size"), bytes(pkg.size)] as [string, string]]),
    ...(pkg.installed ? [[t("store.fact.installedAt"), dateTime(pkg.installed.installed_at)] as [string, string]] : []),
  ];
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-md gap-4">
        <DialogTitle className="text-lg font-semibold">{localized(pkg.name, i18n.language)}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm">{localized(pkg.summary, i18n.language)}</DialogDescription>
        <div className="border-line overflow-hidden rounded-md border"><PackagePreview pkg={pkg} large /></div>
        <p className="text-sm">{t(`store.does.${packageType(pkg)}`)}</p>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-3">
          {facts.map(([label, value]) => <div key={label} className="min-w-0"><dt className="text-muted-fg text-xs">{label}</dt><dd className="break-words">{value}</dd></div>)}
        </dl>
        <PackageNotice pkg={pkg} />
        <div className="flex items-center justify-between gap-2">
          <PackageActions pkg={pkg} />
          <DialogClose>{t("store.close")}</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
