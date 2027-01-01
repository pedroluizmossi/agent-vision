// O texto do agent e o cartão do resultado.

import { memo, useContext, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2Icon, XCircleIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { TEXT_ENTRY_MS } from "@/lib/text-motion";
import { MessageMenu } from "@/components/PluginSurfaces";
import { CopyButton } from "@/components/CopyButton";
import { PanelPlace } from "@/lib/agent-panel";
import { panelsAsText } from "@/lib/agent-panel-text";
import { AnswerMarkdown } from "@/components/RunCommand";
import { MessageId, RESULT_ID, type TaskResult } from "./transcript-parts";

/** `shown`: o que o cartão mostra quando não é o resultado inteiro. */
export function ResultCard({ result, shown }: { result: TaskResult; shown?: string }) {
  const { t } = useTranslation();
  const copy = panelsAsText(result.text);
  const title = t(result.failed ? "task.reason" : "task.result");
  return (
    <section
      id={RESULT_ID}
      aria-label={title}
      className={cx(
        "flex scroll-mt-4 flex-col gap-3 rounded-lg border p-4",
        result.failed ? "border-failed/60 bg-failed/5" : "border-completed/60 bg-completed/5",
      )}
    >
      <header className={cx("flex items-center gap-2 text-sm font-semibold", result.failed ? "text-failed" : "text-completed")}>
        {result.failed ? <XCircleIcon aria-hidden className="size-4" /> : <CheckCircle2Icon aria-hidden className="size-4" />}
        <h3>{title}</h3>
        <span className="ms-auto">
          <CopyButton text={copy} label={t(result.failed ? "task.copyReason" : "task.copyResult")} />
        </span>
      </header>
      <MessageMenu text={copy}><AgentText text={shown ?? result.text} /></MessageMenu>
    </section>
  );
}

/** O Markdown da resposta: o único lugar em que um bloco `spec` vira painel e um de comando ganha **Executar**. */
function AgentText(props: { text: string; live?: boolean; caret?: boolean; arriving?: boolean }) {
  return <PanelPlace value={useContext(MessageId)}><AnswerMarkdown {...props} /></PanelPlace>;
}

/** Um texto do agent; o mesmo componente serve à resposta ao vivo e ao texto gravado que a substitui. */
export const TextPart = memo(function TextPart({ text, live, caret, busy }: { text: string; live: boolean; caret: boolean; busy: boolean }) {
  // Uma parte já recebida só anima na entrada. O Streamdown bloqueia as ações e segue a rolagem
  // dos blocos enquanto isAnimating vale, inclusive quando já não chega texto.
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    if (!live || busy) return;
    const timer = window.setTimeout(() => setEntered(true), TEXT_ENTRY_MS);
    return () => window.clearTimeout(timer);
  }, [live, busy]);
  return (
    <div aria-live={busy ? "polite" : undefined} aria-busy={busy || undefined}>
      <MessageMenu text={busy ? text : panelsAsText(text)}><AgentText text={text} live={live && (busy || !entered)} caret={caret} arriving={busy} /></MessageMenu>
    </div>
  );
});
