import { useTranslation } from "react-i18next";
import { InfoIcon } from "lucide-react";
import { useDaemonEmbedded } from "@/lib/tauri";

/**
 * Dica no Delegar: com o daemon que o app subiu (embutido, no Linux e no Windows), fechar o app para as
 * tarefas. Fora do desktop, ou com o daemon de fora, não aparece.
 */
export function EmbeddedDaemonHint({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation();
  const embedded = useDaemonEmbedded();
  if (!enabled || !embedded) return null;
  return (
    <p className="text-muted-fg flex basis-full items-start gap-1.5 text-xs">
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      {t("delegate.embeddedDaemon")}
    </p>
  );
}
