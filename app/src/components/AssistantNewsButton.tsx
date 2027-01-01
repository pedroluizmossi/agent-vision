import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { SparklesIcon } from "lucide-react";
import { awaitsUser, useAssistantMark } from "@/lib/assistant-news";
import { cx } from "@/lib/cx";
import { toolWindows } from "@/lib/tool-windows";

/** Sem as faixas, o Assistente não tem botão na tela: este aparece no cabeçalho só enquanto há algo dele que o usuário não viu. */
export function AssistantNewsButton() {
  const { t } = useTranslation();
  const mark = useAssistantMark(true);
  if (!mark) return null;
  const label = t(`help.mark.${mark}`);
  return (
    <Button aria-label={label} title={label} onClick={() => toolWindows.show("help", { focus: true })}
      className="text-muted-fg hover:text-fg relative border-transparent bg-transparent px-2 shadow-none">
      <SparklesIcon aria-hidden />
      <span aria-hidden data-unseen={mark} className={cx("rounded-pill absolute end-0.5 top-0.5 size-2", awaitsUser(mark) ? "bg-waiting" : "bg-primary")} />
    </Button>
  );
}
