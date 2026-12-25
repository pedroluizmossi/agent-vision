// App, daemon e última publicada, lado a lado: nas Novidades e em Configurações → Sistema.
import { useTranslation } from "react-i18next";
import { useVersions } from "@/lib/update";

export function VersionTable({ latest }: { latest: string | null }) {
  const { t } = useTranslation();
  const { app, daemon } = useVersions();
  const rows = [["app", app], ["daemon", daemon], ["latest", latest]] as const;
  return (
    <dl className="flex flex-wrap gap-x-6 gap-y-1 text-sm">
      {rows.map(([id, version]) => (
        <div key={id} data-version={id} className="flex items-baseline gap-1.5">
          <dt className="text-muted-fg text-xs">{t(`news.version.${id}`)}</dt>
          <dd className="tabular-nums">{version ?? "—"}</dd>
        </div>
      ))}
    </dl>
  );
}
