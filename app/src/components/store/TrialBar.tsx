import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useRouterState } from "@tanstack/react-router";
import { EyeIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { SkinCompanion } from "@/components/companion/SkinCompanion";
import { openInWorld } from "@/lib/live-layout";
import { localized, patchFor, usePackageShell, useInstallPackage, type Trial } from "@/lib/packages";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { validateRootSearch } from "@/router-search";

/** A faixa do Experimentar: o app inteiro já está com o pacote, e nada foi instalado até a pessoa manter. */
export function TrialBar() {
  const { trial } = usePackageShell();
  return trial && <Bar key={trial.sha256} trial={trial} />;
}

function Bar({ trial }: { trial: Trial }) {
  const { t, i18n } = useTranslation();
  const { stop } = usePackageShell();
  const { liveSkin } = useUserSettings();
  const update = useUpdateUserSettings();
  const install = useInstallPackage();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const [error, setError] = useState<string | null>(null);
  const keep = async () => {
    setError(null);
    try {
      await install.mutateAsync({ id: trial.id, sha256: trial.sha256 });
      update(patchFor(trial.id, trial.items));
      stop();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const has = (type: string) => trial.items.some((item) => item.type === type);
  const { companion } = patchFor(trial.id, trial.items);
  return (
    <section aria-label={t("store.trial.label")} className="border-line bg-primary/10 flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b px-4 py-2 text-sm">
      {/* O companheiro só aparece numa conversa aberta ou com agents trabalhando: aqui ele se mostra em qualquer tela. */}
      {companion && companion !== "off" && companion !== "cli" ? <SkinCompanion skin={liveSkin} mascot={companion} mood="working" /> : <EyeIcon aria-hidden className="size-4 shrink-0" />}
      <p role="status" className="min-w-0 flex-1">
        <span className="font-medium">{t("store.trial.title", { name: localized(trial.name, i18n.language) })}</span>{" "}
        <span className="text-muted-fg">{t("store.trial.text")}{companion && ` ${t("store.trial.mascot")}`}</span>
      </p>
      {error && <p role="alert" className="text-failed basis-full">{error}</p>}
      {/* Um visual só aparece no Mundo: o link leva até lá. */}
      {has("skin") && path !== "/live" && <Button className="no-underline" render={<Link to="/live" search={(s) => validateRootSearch(s)} onClick={openInWorld} />}>{t("store.trial.world")}</Button>}
      <Button onClick={stop} disabled={install.isPending}>{t("store.trial.undo")}</Button>
      <Button className="bg-primary text-primary-fg border-primary" onClick={() => void keep()} disabled={install.isPending}>{t("store.trial.keep")}</Button>
    </section>
  );
}
