import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CopyIcon } from "lucide-react";

/** Botão só com ícone que copia `text` e avisa por toast. */
export function CopyButton({ text, label }: { text: string; label: string }) {
  const { t } = useTranslation();
  return (
    <Button
      aria-label={label}
      title={label}
      onClick={() =>
        navigator.clipboard.writeText(text).then(
          () => toast.success(t("task.copied")),
          (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
        )
      }
      className="text-muted-fg h-auto border-transparent bg-transparent px-1 py-0.5 shadow-none"
    >
      <CopyIcon aria-hidden className="size-3.5" />
    </Button>
  );
}
