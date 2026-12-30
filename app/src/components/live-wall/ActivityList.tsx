// As últimas linhas de atividade de um cartão.

import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { plainText } from "@/lib/work-item-list";
import { Markdown } from "@/components/Content";
import { memo } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, BrainIcon, CheckCircle2Icon, WrenchIcon } from "lucide-react";
import { toolAction, toolDetail, activityItems, type LiveLine } from "@/lib/live";
import { count } from "@/lib/format";

const wallMarkdown = { img: ({ alt }: { alt?: string }) => <span>{alt}</span> };
const WallMessage = memo(function WallMessage({ text }: { text: string }) {
  return <Markdown text={text} components={wallMarkdown} className="text-[13px]" />;
});

type ActivityLine = Pick<LiveLine, "kind" | "text"> & { seq?: number; at?: string | null };

/**
 * A atividade de um cartão: a fala do agent em destaque, os pedidos do usuário num balão e as chamadas de
 * ferramenta seguidas num bloco que abre os detalhes de cada chamada.
 */
export function ActivityList({ lines, compact, asker }: {
  lines: ReadonlyArray<ActivityLine>;
  compact?: boolean;
  /** Quem escreveu os pedidos, quando não foi o usuário (numa subtarefa, quem a delegou). */
  asker?: string;
}) {
  const { t } = useTranslation();
  return activityItems(lines).map((item) => {
    if (item.kind === "tools") {
      const last = item.tools.at(-1)!.line.text;
      const detail = toolDetail(last);
      return (
        <li key={item.key} className="bg-muted/40 rounded-md px-2 py-1 last:bg-running/10">
          <Collapsible>
            <CollapsibleTrigger title={last} className="flex w-full min-w-0 items-center gap-2 text-start text-xs">
              <WrenchIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
              <span className="truncate">{t(`live.tool.${toolAction(last)}`)}</span>
              {detail && <span className="text-muted-fg min-w-0 truncate font-mono">{detail}</span>}
              {item.tools.length > 1 && <span className="text-muted-fg ms-auto shrink-0">{t("live.calls")} · {count(item.tools.length)}</span>}
            </CollapsibleTrigger>
            <CollapsiblePanel>
              {item.tools.map(({ key, line }) => (
                <pre key={key} className="border-line text-muted-fg border-t py-1.5 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{line.text}</pre>
              ))}
            </CollapsiblePanel>
          </Collapsible>
        </li>
      );
    }
    const { line } = item;
    const label = <span className="sr-only">{t(`live.kind.${line.kind}`)}:</span>;
    if (compact) return <li key={item.key} className="truncate" title={line.text}>{label}{plainText(line.text)}</li>;
    switch (line.kind) {
      case "agent":
        return (
          <li key={item.key} className="av-text-enter border-primary/60 text-fg border-s-2 ps-2 text-[13px] leading-relaxed break-words">
            {label}<WallMessage text={line.text} />
          </li>
        );
      case "user":
        return (
          <li key={item.key} className="av-text-enter bg-primary/10 text-fg rounded-md px-2 py-1 text-[13px] leading-relaxed break-words">
            <span aria-hidden className="text-muted-fg me-1.5 text-xs font-medium">{asker ?? t("live.kind.user")}</span>
            {label}<WallMessage text={line.text} />
          </li>
        );
      case "result":
        return (
          <li key={item.key} className="av-text-enter text-fg flex items-start gap-1.5 text-[13px] leading-relaxed break-words">
            <CheckCircle2Icon aria-hidden className="text-completed mt-1 size-3.5 shrink-0" />
            <div className="min-w-0">{label}<WallMessage text={line.text} /></div>
          </li>
        );
      case "error":
        return (
          <li key={item.key} className="av-text-enter text-failed flex items-start gap-1.5 break-words">
            <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-3 min-w-0">{label}{line.text}</span>
          </li>
        );
      default:
        return (
          <li key={item.key} className="av-text-enter text-muted-fg flex items-start gap-1.5 italic">
            <BrainIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-2 min-w-0">{label}{line.text}</span>
          </li>
        );
    }
  });
}
