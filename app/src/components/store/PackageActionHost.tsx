import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { packageTargetOf, type PackageTarget } from "@/lib/actions/packages";
import { packageOf } from "@/lib/package-id";
import { localized, patchFor, usePackageShell, useInstallPackage, useRemovePackage, patchWithout, type PackageView } from "@/lib/packages";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";

/** Quem executa as ações de um pacote da loja (`lib/actions/packages.ts`), montado uma vez no shell. */
export function PackageActionHost() {
  const { t, i18n } = useTranslation();
  const update = useUpdateUserSettings();
  const shell = usePackageShell();
  const install = useInstallPackage();
  const { busy, track } = useBusyKeys();
  const [removing, setRemoving] = useState<PackageView>();
  const free = ({ pkg }: PackageTarget) => !busy.has(pkg.id);
  const attempt = (pkg: PackageView, work: () => Promise<unknown>) => void track(pkg.id, work).catch((error: unknown) =>
    toast.error(t("store.failed", { name: localized(pkg.name, i18n.language) }), { description: error instanceof Error ? error.message : String(error) }));
  const use = (pkg: PackageView) => update(patchFor(pkg.id, pkg.items));
  const get = async (pkg: PackageView) => {
    await install.mutateAsync({ id: pkg.id, sha256: pkg.sha256 });
    // A prévia do mesmo pacote já cumpriu o papel dela.
    if (shell.trial?.id === pkg.id) shell.stop();
  };
  useTargetHandler("packages.try", packageTargetOf, ({ pkg }) => attempt(pkg, () => shell.start(pkg)), free);
  useTargetHandler("packages.install", packageTargetOf, ({ pkg }) => attempt(pkg, async () => {
    await get(pkg);
    toast.success(t("store.installed", { name: localized(pkg.name, i18n.language) }), { action: { label: t("store.useNow"), onAction: () => use(pkg) } });
  }), free);
  useTargetHandler("packages.update", packageTargetOf, ({ pkg }) => attempt(pkg, () => get(pkg)), free);
  useTargetHandler("packages.use", packageTargetOf, ({ pkg }) => use(pkg), free);
  useTargetHandler("packages.remove", packageTargetOf, ({ pkg }) => setRemoving(pkg), free);
  return removing && <RemovePackage key={removing.id} pkg={removing} close={() => setRemoving(undefined)} />;
}

function RemovePackage({ pkg, close }: { pkg: PackageView; close: () => void }) {
  const { t, i18n } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const remove = useRemovePackage();
  const title = t("store.removeTitle", { name: localized(pkg.name, i18n.language) });
  const confirm = () => remove.mutate(pkg.id, {
    onSuccess: () => {
      // O que apontava para ele volta ao padrão; reinstalar depois não muda a aparência sem a pessoa pedir.
      const patch = patchWithout(settings, (id) => packageOf(id) === pkg.id);
      if (Object.keys(patch).length > 0) update(patch);
      close();
    },
  });
  return (
    <AlertDialog open onOpenChange={(open) => !open && close()}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{[pkg.used && t("store.removeUsed"), t(pkg.listed ? "store.removeListed" : "store.removeUnlisted")].filter(Boolean).join(" ")}</AlertDialogDescription>
        {remove.isError && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("store.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={title} onClick={confirm}>{t("store.remove")}</Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
