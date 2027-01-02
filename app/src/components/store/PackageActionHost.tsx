import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { api, type InstalledPackage } from "@/api";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { packageTargetOf, type PackageTarget } from "@/lib/actions/packages";
import { runAction } from "@/lib/actions";
import { packageOf } from "@/lib/package-id";
import { stylePatch } from "@/lib/theme-style";
import { localized, packageClass, patchFor, pluginItem, storeLanguage, usePackageShell, useInstallPackage, useRemovePackage, patchWithout, type PackageView } from "@/lib/packages";
import { PLUGINS_KEY } from "@/lib/plugins";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { useOpenGuide, type GuideType } from "./PackageContents";
import { PackageReview } from "./PackageReview";
import { PluginUpdate } from "./PluginUpdate";
import { mainItem } from "./PackageCard";

/** Quem executa as ações de um pacote da loja (`lib/actions/packages.ts`), montado uma vez no shell. */
export function PackageActionHost() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const update = useUpdateUserSettings();
  const shell = usePackageShell();
  const install = useInstallPackage();
  const { busy, track } = useBusyKeys();
  const openGuide = useOpenGuide();
  const [removing, setRemoving] = useState<PackageView>();
  const [reviewing, setReviewing] = useState<PackageView>();
  const [updating, setUpdating] = useState<PackageView>();
  const free = ({ pkg }: PackageTarget) => !busy.has(pkg.id);
  const attempt = (pkg: PackageView, work: () => Promise<unknown>) => void track(pkg.id, work).catch((error: unknown) =>
    toast.error(t("store.failed", { name: localized(pkg.name, i18n.language) }), { description: error instanceof Error ? error.message : String(error) }));
  const settings = useUserSettings();
  const use = (pkg: PackageView) => {
    update(patchFor(pkg.id, pkg.items));
    // O estilo é só oferecido: quem escolheu as fontes e os cantos pode querer ficar com eles.
    const theme = pkg.items.find((item) => item.type === "theme");
    const style = stylePatch(settings, theme?.style);
    if (Object.keys(style).length > 0) toast(t("settings.style.offer", { name: localized(theme!.name, i18n.language) }), { action: { label: t("settings.style.use"), onAction: () => update(style) } });
  };
  const get = async (pkg: PackageView) => {
    await install.mutateAsync({ id: pkg.id, sha256: pkg.sha256, language: storeLanguage(i18n.language), replace: [] });
    const item = pluginItem(pkg);
    // A instalação já deu certo: uma releitura que falha não pode dizer o contrário.
    if (item) return approve(item.id, !pkg.installed).catch(() => void toast.success(
      t(pkg.installed ? "store.updated" : "store.installed", { name: localized(pkg.name, i18n.language) }), { description: t("store.pluginUnread") }));
    // A prévia do mesmo pacote já cumpriu o papel dela.
    if (shell.trial?.some((part) => part.id === pkg.id)) shell.stop();
  };
  // Instalar não liga: a aprovação vem em seguida, e fechá-la deixa o plugin desligado. Numa atualização, só se ele pede algo diferente.
  const approve = async (id: string, fresh: boolean) => {
    const plugin = (await qc.fetchQuery({ queryKey: PLUGINS_KEY, queryFn: api.plugins })).find((other) => other.id === id);
    if (plugin && (fresh ? plugin.status === "disabled" : plugin.status === "needs_approval")) runAction("plugins.approve", { kind: "plugin", plugin });
  };
  // Depois de instalar, a pessoa cai onde ela liga ou usa o que chegou. Numa atualização, fica onde está.
  const settled = async (pkg: PackageView, record: InstalledPackage, flagged: boolean) => {
    setReviewing(undefined);
    const name = localized(pkg.name, i18n.language);
    const first = mainItem(record.items);
    const target = record.placed?.find((placed) => placed.item === first.id)?.target;
    if (pkg.installed || !target) return void toast.success(t(pkg.installed ? "store.updated" : "store.installed", { name }));
    if (first.type === "connection") {
      const found = await qc.fetchQuery({ queryKey: ["connections"], queryFn: api.connections }).catch(() => []);
      const connection = found.find((other) => other.name === target);
      if (connection) runAction("connection.edit", { kind: "connection", connection });
      // Instalado, mas sem a conexão para abrir: a pessoa precisa saber que ela existe e está desligada.
      else toast.success(t("store.installed", { name }), { description: t("store.connectionUnread") });
      return;
    }
    const type = first.type as GuideType;
    toast.success(t("store.installed", { name }), {
      ...(type === "skill" && !flagged && { description: t("store.skillNowhere") }),
      action: { label: t(type === "skill" && flagged ? "store.openItem.skillInUse" : `store.openItem.${type}`), onAction: () => openGuide(type, target) },
    });
  };
  const owned = (pkg: PackageView) => packageClass(pkg) === "owned";
  useTargetHandler("packages.try", packageTargetOf, ({ pkg }) => attempt(pkg, () => shell.start([pkg])), free);
  useTargetHandler("packages.install", packageTargetOf, ({ pkg }) => owned(pkg) ? setReviewing(pkg) : attempt(pkg, async () => {
    await get(pkg);
    if (!pluginItem(pkg)) toast.success(t("store.installed", { name: localized(pkg.name, i18n.language) }), { action: { label: t("store.useNow"), onAction: () => use(pkg) } });
  }), free);
  useTargetHandler("packages.update", packageTargetOf, ({ pkg }) => owned(pkg) ? setReviewing(pkg) : pluginItem(pkg) ? setUpdating(pkg) : attempt(pkg, () => get(pkg)), free);
  useTargetHandler("packages.use", packageTargetOf, ({ pkg }) => use(pkg), free);
  useTargetHandler("packages.remove", packageTargetOf, ({ pkg }) => setRemoving(pkg), free);
  return <>
    {removing && <RemovePackage key={removing.id} pkg={removing} close={() => setRemoving(undefined)} />}
    {updating && <PluginUpdate key={updating.sha256} pkg={updating} onClose={() => setUpdating(undefined)} onConfirm={() => { setUpdating(undefined); attempt(updating, () => get(updating)); }} />}
    {reviewing && <PackageReview key={reviewing.sha256} pkg={reviewing} onClose={() => setReviewing(undefined)} onDone={(record, flagged) => void settled(reviewing, record, flagged)} />}
  </>;
}

function RemovePackage({ pkg, close }: { pkg: PackageView; close: () => void }) {
  const { t, i18n } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const remove = useRemovePackage((gone) => {
    // O que apontava para ele volta ao padrão; reinstalar depois não muda a aparência sem a pessoa pedir.
    const patch = patchWithout(settings, (id) => packageOf(id) === gone);
    if (Object.keys(patch).length > 0) update(patch);
  });
  const title = t("store.removeTitle", { name: localized(pkg.name, i18n.language) });
  const confirm = () => remove.mutate(pkg.id, { onSuccess: close });
  return (
    <AlertDialog open onOpenChange={(open) => !open && close()}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{[pkg.used && t("store.removeUsed"), pluginItem(pkg) && t("store.removePlugin"), packageClass(pkg) === "owned" && t((pkg.installed?.edited?.length ?? 0) > 0 ? "store.removeOwnedEdited" : "store.removeOwned"), t(pkg.listed ? "store.removeListed" : "store.removeUnlisted")].filter(Boolean).join(" ")}</AlertDialogDescription>
        {remove.isError && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("store.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={title} onClick={confirm}>{t("store.remove")}</Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
