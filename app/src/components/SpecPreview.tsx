import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CopyIcon } from "lucide-react";
import { api, type TaskPreview, type TaskSpecInput } from "@/api";
import { defineControl } from "@/lib/control-actions";

const copyAction = defineControl("specPreview.copy", "preview.copy");


const commandLine = (preview: TaskPreview) =>
  [preview.program, ...preview.args.map((a) => (/[\s"']/.test(a) ? JSON.stringify(a) : a))].join(" ");

/** Mostra o que o agent vai receber (instruções finais e comando da CLI), pedido ao daemon ao abrir. */
export function SpecPreview({ spec, disabled }: { spec: () => TaskSpecInput; disabled: boolean }) {
  const { t } = useTranslation();
  const [preview, setPreview] = useState<TaskPreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = async () => {
    setError(null);
    try {
      setPreview(await api.previewTask(spec()));
    } catch (e) {
      setPreview(null);
      setError(e instanceof Error ? e.message : t("preview.error"));
    }
  };
  return (
    <Collapsible onOpenChange={(open) => open && void load()}>
      <CollapsibleTrigger disabled={disabled} className="h-auto border-0 bg-transparent px-0 text-sm">
        {t("preview.title")}
      </CollapsibleTrigger>
      <CollapsiblePanel className="mt-2 flex flex-col gap-2 text-xs">
        {error && <p role="alert" className="text-failed">{error}</p>}
        {preview && (
          <>
            <div>
              <p className="text-muted-fg mb-1">{t("preview.instructions")}</p>
              <pre aria-label={t("preview.instructions")} className="border-line bg-muted max-h-48 overflow-auto rounded-md border p-2 whitespace-pre-wrap">
                {preview.instructions ?? t("preview.none")}
              </pre>
            </div>
            {(preview.labels?.length ?? 0) > 0 && (
              <p>
                <span className="text-muted-fg">{t("preview.labels")}</span>{" "}
                <span aria-label={t("preview.labels")}>{preview.labels!.join(", ")}</span>
              </p>
            )}
            <div>
              <div className="mb-1 flex items-center justify-between gap-2">
                <p className="text-muted-fg">{t("preview.command", { cwd: preview.cwd })}</p>
                <Button
                  className="h-6 px-2 text-xs"
                  {...copyAction.button(() => void navigator.clipboard.writeText(commandLine(preview)).then(() => toast.success(t("preview.copied"))))}
                >
                  <CopyIcon aria-hidden className="size-3" /> {t("preview.copy")}
                </Button>
              </div>
              <pre aria-label={t("preview.commandLabel")} className="border-line bg-muted max-h-32 overflow-auto rounded-md border p-2 whitespace-pre-wrap">
                {commandLine(preview)}
              </pre>
            </div>
          </>
        )}
      </CollapsiblePanel>
    </Collapsible>
  );
}
