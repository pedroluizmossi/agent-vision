import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DatabaseBackupIcon } from "lucide-react";
import { tauri } from "@/lib/tauri";

/** Depois de atualizar, o daemon copia o banco antes de atender, e isso leva segundos: diz o que a abertura está esperando. */
export function PreparingNotice() {
  const { t } = useTranslation();
  const { data } = useQuery({
    queryKey: ["daemon-preparing"],
    // Um shell antigo não tem o comando.
    queryFn: async () => (await tauri()?.core.invoke<boolean>("daemon_preparing").catch(() => false)) === true,
    enabled: !!tauri(),
    refetchInterval: 300,
    gcTime: 0,
  });
  if (!data) return null;
  return (
    <p role="status" className="bg-muted border-line flex items-center gap-2 border-b px-4 py-2 text-sm">
      <DatabaseBackupIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
      {t("router.preparing")}
    </p>
  );
}
