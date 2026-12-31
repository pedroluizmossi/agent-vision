import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DatabaseBackupIcon } from "lucide-react";
import { tauri } from "@/lib/tauri";

/** O daemon de uma versão nova copia o banco antes de atender, e isso leva segundos. Pergunta ao shell enquanto `waiting`. */
export function useDaemonPreparing(waiting: boolean): boolean {
  const { data } = useQuery({
    queryKey: ["daemon-preparing"],
    // Um shell antigo não tem o comando.
    queryFn: async () => (await tauri()?.core.invoke<boolean>("daemon_preparing").catch(() => false)) === true,
    enabled: waiting && !!tauri(),
    refetchInterval: 300,
    gcTime: 0,
  });
  return waiting && data === true;
}

/** Diz o que a abertura está esperando. */
export function PreparingNotice() {
  const { t } = useTranslation();
  if (!useDaemonPreparing(true)) return null;
  return (
    <p role="status" className="bg-muted border-line flex items-center gap-2 border-b px-4 py-2 text-sm">
      <DatabaseBackupIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
      {t("router.preparing")}
    </p>
  );
}
