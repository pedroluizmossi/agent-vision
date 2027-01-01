import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useRouterState } from "@tanstack/react-router";
import { EyeIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { SkinCompanion } from "@/components/companion/SkinCompanion";
import { openInWorld } from "@/lib/live-layout";
import { isPackageItem } from "@/lib/package-id";
import { localized, storeLanguage, type Trial, trialPatch, useInstallPackage, usePackages, usePackageShell } from "@/lib/packages";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { validateRootSearch } from "@/router-search";

/** A faixa do Experimentar: o app inteiro já está com o pacote, e nada foi instalado até a pessoa manter. */
export function TrialBar() {
  const { trial } = usePackageShell();
  return trial && <Bar key={trial.map((part) => part.sha256).join()} trial={trial} />;
}

function Bar({ trial }: { trial: Trial }) {
  const { t, i18n } = useTranslation();
  const { stop } = usePackageShell();
  const { liveSkin } = useUserSettings();
  const update = useUpdateUserSettings();
  const install = useInstallPackage();
  const here = usePackages().data;
  const path = useRouterState({ select: (s) => s.location.pathname });
  const [error, setError] = useState<string | null>(null);
  const keep = async () => {
    setError(null);
    try {
      for (const { id, sha256 } of trial) {
        // Numa coleção, um deles pode já estar aqui.
        if (!here?.some((pkg) => pkg.id === id && pkg.sha256 === sha256)) await install.mutateAsync({ id, sha256, language: storeLanguage(i18n.language), replace: [] });
      }
      update(trialPatch(trial));
      stop();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const has = (type: string) => trial.some((part) => part.items.some((item) => item.type === type));
  const { companion } = trialPatch(trial);
  const names = new Intl.ListFormat(i18n.resolvedLanguage, { style: "long", type: "conjunction" }).format(trial.map((part) => localized(part.name, i18n.language)));
  return (
    <section aria-label={t("store.trial.label")} className="border-line bg-primary/10 flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b px-4 py-2 text-sm">
      {/* O companheiro só aparece numa conversa aberta ou com agents trabalhando: aqui ele se mostra em qualquer tela. */}
      {isPackageItem(companion) ? <SkinCompanion skin={liveSkin} mascot={companion} mood="working" /> : <EyeIcon aria-hidden className="size-4 shrink-0" />}
      <p role="status" className="min-w-0 flex-1">
        <span className="font-medium">{t("store.trial.title", { name: names })}</span>{" "}
        <span className="text-muted-fg">{t("store.trial.text")}{companion && ` ${t("store.trial.mascot")}`}{has("icon") && ` ${t("store.trial.icon")}`}</span>
      </p>
      {error && <p role="alert" className="text-failed basis-full">{error}</p>}
      {/* Um visual só aparece no Mundo: o link leva até lá. */}
      {has("skin") && path !== "/live" && <Button className="no-underline" render={<Link to="/live" search={(s) => validateRootSearch(s)} onClick={openInWorld} />}>{t("store.trial.world")}</Button>}
      <Button onClick={stop} disabled={install.isPending}>{t("store.trial.undo")}</Button>
      <Button className="bg-primary text-primary-fg border-primary" onClick={() => void keep()} disabled={install.isPending}>{t("store.trial.keep")}</Button>
    </section>
  );
}
