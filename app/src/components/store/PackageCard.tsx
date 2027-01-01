import { useTranslation } from "react-i18next";
import { TriangleAlertIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { ActionButton } from "@/components/ActionButton";
import { PlainButton } from "@/components/PlainButton";
import { StatusPill } from "@/components/settings/PluginsPanel";
import { runAction } from "@/lib/actions";
import { useConnections } from "@/lib/connections";
import type { PackageItem } from "@/api";
import { localized, packageClass, pluginItem, serverItem, type PackageView } from "@/lib/packages";
import { usePlugins } from "@/lib/plugins";
import { GUIDE_TYPES, useOpenGuide, useTypeLine } from "./PackageContents";
import { PackageCover } from "./PackageCover";
import { usePluginPlaces } from "./PluginAsks";

/** O item por onde se começa a usar um pacote. Num que traz um preset, é ele: a skill já vale nele. */
export const mainItem = (items: readonly PackageItem[]): PackageItem => items.find((item) => item.type === "preset") ?? items[0]!;

/** O plugin instalado de um pacote da loja: o estado, ligar e desligar são os de Configurações → Plugins. */
function PluginActions({ id }: { id: string }) {
  const { t } = useTranslation();
  const plugin = usePlugins().data?.find((other) => other.id === id);
  if (!plugin) return null;
  const target = { kind: "plugin" as const, plugin };
  return <>
    <ActionButton id="plugins.approve" target={target} />
    <ActionButton id="plugins.disable" target={target} />
    <Button title={t("store.managePlugin")} onClick={() => runAction("app.settings", { tab: "plugins" })}>{t("store.configurePlugin")}</Button>
  </>;
}

/** A conexão que o pacote criou, com o nome que ela tiver agora. */
function usePackageConnection(pkg: PackageView) {
  const item = pkg.installed ? serverItem(pkg) : undefined;
  const list = useConnections(!!item).data;
  return item && list?.find((connection) => connection.package === `${pkg.id}/${item.id}`);
}

export function ServerActions({ pkg }: { pkg: PackageView }) {
  const connection = usePackageConnection(pkg);
  if (!connection) return null;
  const target = { kind: "connection" as const, connection };
  return <>
    <ActionButton id="connection.toggle" target={target} />
    <ActionButton id="connection.edit" target={target} />
  </>;
}

/** Um botão por tipo, para o primeiro item dele que ainda está aqui. */
function GuideActions({ pkg }: { pkg: PackageView }) {
  const { t } = useTranslation();
  const open = useOpenGuide();
  return GUIDE_TYPES.flatMap((type) => {
    const item = pkg.items.find((other) => other.type === type);
    const target = pkg.installed?.placed?.find((placed) => placed.item === item?.id)?.target;
    return target ? [<Button key={type} onClick={() => open(type, target)}>{t(type === "skill" ? "store.openItem.skillInUse" : `store.openItem.${type}`)}</Button>] : [];
  });
}

/** O estado do plugin ou do servidor instalado. */
export function usePackageStatus(pkg: PackageView) {
  const plugins = usePlugins().data;
  const connection = usePackageConnection(pkg);
  const plugin = pkg.installed && pluginItem(pkg);
  return plugin ? plugins?.find((other) => other.id === plugin.id)?.status : connection && (connection.enabled ? "enabled" as const : "disabled" as const);
}

export function PackageState({ pkg }: { pkg: PackageView }) {
  const status = usePackageStatus(pkg);
  return status ? <StatusPill status={status} /> : null;
}

/** O próximo passo de um pacote, para o cartão: um botão (ou Experimentar e Instalar em aparência), ou que ele já está aqui. O resto fica na página dele e em Instalados. */
export function QuickAction({ pkg }: { pkg: PackageView }) {
  const { t } = useTranslation();
  const target = { kind: "package" as const, pkg };
  const look = packageClass(pkg) === "look";
  if (pkg.needsApp) return null;
  if (pkg.update) return <ActionButton id="packages.update" target={target} noIcon className="bg-primary text-primary-fg border-primary" />;
  if (pkg.installed) return look && !pkg.used ? <ActionButton id="packages.use" target={target} noIcon /> : <span className="text-muted-fg text-sm">{t(pkg.used ? "store.used" : "store.here")}</span>;
  if (look) {
    return (
      <div className="flex flex-wrap items-center gap-2">
        <ActionButton id="packages.try" target={target} noIcon />
        <ActionButton id="packages.install" target={target} noIcon />
      </div>
    );
  }
  return <ActionButton id="packages.install" target={target} noIcon />;
}

/** O que dá para fazer com o pacote agora. Cada botão só aparece quando se aplica. `main` destaca o primeiro passo. */
export function PackageActions({ pkg, main = false }: { pkg: PackageView; main?: boolean }) {
  const { t } = useTranslation();
  const target = { kind: "package" as const, pkg };
  const plugin = pluginItem(pkg);
  const strong = main ? "bg-primary text-primary-fg border-primary" : undefined;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <ActionButton id="packages.try" target={target} className={strong} />
      <ActionButton id="packages.update" target={target} className={strong} />
      <ActionButton id="packages.install" target={target} className={packageClass(pkg) === "look" ? undefined : strong} />
      <ActionButton id="packages.use" target={target} />
      {plugin && pkg.installed && <PluginActions id={plugin.id} />}
      {pkg.installed && serverItem(pkg) && <ServerActions pkg={pkg} />}
      <GuideActions pkg={pkg} />
      {pkg.used && <span className="text-muted-fg text-sm">{t("store.used")}</span>}
      <ActionButton id="packages.remove" target={target} variant="ghost" iconOnly />
    </div>
  );
}

/** Por que o pacote não pode ser instalado, ou por que a loja o tirou do ar. */
export function PackageNotice({ pkg }: { pkg: PackageView }) {
  const { t, i18n } = useTranslation();
  const revoked = pkg.installed?.revoked;
  const passive = pkg.items.some((item) => item.type === "preset" || item.type === "workflow");
  const text = revoked ? t(revoked.action === "disable" && passive ? "store.revoked.passive" : `store.revoked.${revoked.action}`, { reason: localized(revoked.reason, i18n.language) })
    : pkg.needsApp ? t("store.needsApp", { version: pkg.needsApp })
    : pkg.installed?.modified ? t("store.modified")
    : (pkg.installed?.edited?.length ?? 0) > 0 ? t("store.edited")
    : pkg.installed && !pkg.listed ? t("store.unlisted")
    : null;
  if (!text) return null;
  return <p className="text-muted-fg flex items-start gap-1.5 text-xs"><TriangleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-3.5 shrink-0" /> <span>{text}</span></p>;
}

export function PackageCard({ pkg, onOpen }: { pkg: PackageView; onOpen: () => void }) {
  const { t, i18n } = useTranslation();
  const typeLine = useTypeLine();
  const name = localized(pkg.name, i18n.language);
  const places = usePluginPlaces(pluginItem(pkg)).join(", ");
  const open = t("store.open", { name });
  return (
    <li aria-label={name} className="border-line flex min-w-0 flex-col overflow-hidden rounded-lg border bg-[var(--av-surface)]">
      <PlainButton aria-label={open} title={open} onClick={onOpen} className="border-line block h-36 cursor-pointer border-b"><PackageCover pkg={pkg} /></PlainButton>
      <div className="flex min-w-0 flex-1 flex-col gap-3 p-3">
        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex items-center gap-2">
            <h3 className="truncate text-sm font-semibold" title={name}>{name}</h3>
            <PackageState pkg={pkg} />
          </div>
          <p className="text-muted-fg text-xs">{typeLine(pkg)} · {pkg.author}</p>
          <p className="text-muted-fg text-sm">{localized(pkg.summary, i18n.language)}</p>
          {places && <p className="text-muted-fg truncate text-xs" title={places}>{t("store.places")}: {places}</p>}
        </div>
        <PackageNotice pkg={pkg} />
        <div className="mt-auto"><QuickAction pkg={pkg} /></div>
      </div>
    </li>
  );
}

/** Um pacote instalado, com tudo o que dá para fazer com ele. */
export function InstalledRow({ pkg, onOpen }: { pkg: PackageView; onOpen: () => void }) {
  const { t, i18n } = useTranslation();
  const typeLine = useTypeLine();
  const name = localized(pkg.name, i18n.language);
  const open = t("store.open", { name });
  return (
    <li aria-label={name} className="flex flex-wrap items-center gap-x-4 gap-y-2 p-3">
      <PlainButton aria-label={open} title={open} onClick={onOpen} className="border-line block h-16 w-28 shrink-0 cursor-pointer overflow-hidden rounded-sm border"><PackageCover pkg={pkg} size="thumb" /></PlainButton>
      <div className="flex min-w-0 flex-[1_1_14rem] flex-col gap-1">
        <p className="flex items-center gap-2 text-sm"><span className="truncate font-semibold" title={name}>{name}</span><PackageState pkg={pkg} /></p>
        <p className="text-muted-fg text-xs">{typeLine(pkg)} · {pkg.update && pkg.installed ? t("store.versionUpdate", { from: pkg.installed.version, to: pkg.version }) : pkg.version}</p>
        <PackageNotice pkg={pkg} />
      </div>
      <PackageActions pkg={pkg} />
    </li>
  );
}
