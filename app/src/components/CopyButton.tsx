import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, CopyIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const copyAction = defineControl("copyButton.copy", "contextMenu.actions");


/** Quanto tempo o ✓ fica no lugar do ícone de copiar. */
const COPIED_MS = 1500;

/** Botão só com ícone que copia `text`, troca o ícone por um ✓ por um instante e avisa por toast. */
export function CopyButton({ text, label, className }: { text: string; label: string; className?: string }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), COPIED_MS);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <Button
      aria-label={label}
      title={label}
      {...copyAction.button(() =>
        navigator.clipboard.writeText(text).then(
          () => {
            setCopied(true);
            toast.success(t("task.copied"));
          },
          (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
        ))}
      className={cx("text-muted-fg h-auto border-transparent bg-transparent px-1 py-0.5 shadow-none", className)}
    >
      {copied ? (
        <CheckIcon key="copied" aria-hidden className="av-icon-swap text-completed size-3.5" />
      ) : (
        <CopyIcon key="copy" aria-hidden className="size-3.5" />
      )}
    </Button>
  );
}
