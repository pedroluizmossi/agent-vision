import { useTranslation } from "react-i18next";
import type { QueuedMessage } from "@/api";

/** A fila da conversa na máquina, só para ler: ela é de lá, e não há pedido daqui que tire ou mude a ordem de uma mensagem. */
export function RemoteQueue({ machine, queue }: { machine: string; queue: readonly QueuedMessage[] }) {
  const { t } = useTranslation();
  if (!queue.length) return null;
  const title = t("remote.queue.title", { count: queue.length, machine });
  return (
    <section aria-label={title} className="flex flex-col gap-1.5">
      <h3 className="text-muted-fg text-xs font-medium">{title}</h3>
      <ol className="flex max-h-44 flex-col gap-1 overflow-y-auto overscroll-y-contain">
        {queue.map((item) => <li key={item.id} className="bg-muted truncate rounded-md px-3 py-1.5 text-sm" title={item.text}>{item.text}</li>)}
      </ol>
    </section>
  );
}
