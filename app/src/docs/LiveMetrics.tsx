import { Radio } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { useHealth } from "@/lib/daemon";
import { bytes, count } from "@/lib/format";

export function LiveMetrics({ health }: { health: ReturnType<typeof useHealth> }) {
  const { t } = useTranslation();
  const data = health.isError ? undefined : health.data;
  return (
    <footer className="text-muted-fg border-line bg-muted/40 rounded-lg border flex flex-wrap items-center gap-x-6 gap-y-2 px-5 py-4 text-xs">
      <span className="inline-flex items-center gap-2 font-medium">
        <Radio aria-hidden className={data?.ok ? "text-completed" : ""} size={16} />
        {t("inside.live")}
      </span>
      {data?.ok ? <>
        {data.tasks && <span>{t("inside.running")} <b className="text-fg">{count(data.tasks.running)}</b></span>}
        {data.subscribers != null && <span>{t("inside.subscribers")} <b className="text-fg">{count(data.subscribers)}</b></span>}
        {data.db_bytes != null && <span>{t("inside.db")} <b className="text-fg">{bytes(data.db_bytes)}</b></span>}
      </> : health.isPending ? "…" : t("inside.offline")}
    </footer>
  );
}
