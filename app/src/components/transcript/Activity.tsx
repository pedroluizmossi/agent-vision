// Uma ferramenta ou um raciocínio, numa linha que abre.

import { memo, useContext, useState } from "react";
import { useTranslation } from "react-i18next";
import { FilePenIcon, GlobeIcon, TerminalIcon, WrenchIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { cx } from "@/lib/cx";
import { count, toolSummary } from "@/lib/format";
import type { ToolImage } from "@/api";
import type { ContentSize, ToolPatch } from "@/bindings/core";
import { CodeBlock } from "@/components/Content";
import { ToolImages } from "@/components/ToolImages";
import { isEditPreview, ToolEdit } from "@/components/EditPreview";
import { runsCommand, toolPreview } from "@/lib/permissions";
import { CallInStatusLine } from "@/lib/turn-status";
import { shortDetail } from "@/lib/work-steps";
import { toolLabel } from "@/lib/tool-label";
import { useRevealed } from "@/lib/transcript-reveal";
import { ChangeRoots } from "@/components/ChangedFiles";
import type { ToolCall, ToolResult } from "./transcript-parts";

const TOOL_ICONS: Record<string, typeof WrenchIcon> = {
  Bash: TerminalIcon,
  shell: TerminalIcon,
  Edit: FilePenIcon,
  Write: FilePenIcon,
  MultiEdit: FilePenIcon,
  file_change: FilePenIcon,
  WebFetch: GlobeIcon,
  WebSearch: GlobeIcon,
  web_search: GlobeIcon,
};

export function Activity({
  icon,
  title,
  detail,
  tone,
  compact = false,
  callId,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  detail?: string;
  tone?: "running" | "error";
  /** Linha baixa e miúda: chamadas e raciocínio não competem com o texto do agent. */
  compact?: boolean;
  /** A chamada desta linha, para a tela levar até ela (`jumpToCall`). */
  callId?: string;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  useRevealed(callId ? [callId] : [], () => setOpen(true));
  return (
    <Collapsible open={open} onOpenChange={setOpen} data-call={callId}>
      <CollapsibleTrigger
        className={cx(
          "text-muted-fg hover:text-fg flex h-auto max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 text-left [&_svg]:shrink-0",
          compact ? "min-h-6 py-0 text-xs [&_svg]:size-3.5" : "py-0.5 text-sm [&_svg]:size-4",
          tone === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      >
        {/* Erro discreto: o ícone e uma marca em vermelho; a saída do erro fica a um clique. */}
        <span aria-hidden className={cx("flex", tone === "error" && "text-failed")}>{icon}</span>
        <span className={cx("shrink-0", compact ? "text-fg/80" : "text-fg font-medium")}>{title}</span>
        {detail && <span className="min-w-0 truncate font-mono text-xs"> {detail}</span>}
        {tone === "error" && <span className="text-failed shrink-0 text-xs">{t("transcript.callFailed")}</span>}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-2">
          <div className="border-line ml-2 flex flex-col gap-2 border-l pl-4">
            {children}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

export const ToolActivity = memo(function ToolActivity({
  call,
  result,
  running,
  fullChars,
  images,
  taskId,
  imagesInside = false,
  diffInside = true,
  patch,
  full,
}: {
  call?: ToolCall;
  result?: ToolResult;
  running: boolean;
  /** Quantos caracteres a saída tinha, se foi cortada. */
  fullChars?: number;
  /** Imagens que a ferramenta devolveu; aqui dentro só com `imagesInside` (senão ficam à vista, abaixo). */
  images?: ToolImage[];
  taskId?: string;
  imagesInside?: boolean;
  /** O diff de uma edição aqui dentro; sem ele, a linha da edição fica abaixo e aqui só a saída. */
  diffInside?: boolean;
  /** O diff de uma escrita sobre um arquivo que já existia. */
  patch?: ToolPatch;
  /** O tamanho do arquivo escrito, quando a conversa só guarda o começo dele. */
  full?: ContentSize;
}) {
  const { t } = useTranslation();
  const name = call?.name;
  const roots = useContext(ChangeRoots);
  const inLine = useContext(CallInStatusLine).call;
  const preview = call ? toolPreview(call.name, call.input, patch, full) : null;
  const edit = preview && isEditPreview(preview) ? preview : null;
  const Icon = (name && TOOL_ICONS[name]) || WrenchIcon;
  const failed = result?.state === "error";
  const summary = call ? toolSummary(call.input) : "";
  const isShell = name != null && runsCommand(name);
  const output = typeof result?.content === "string" ? result.content : JSON.stringify(result?.content);

  return (
    <Activity
      icon={<Icon />}
      title={name ? toolLabel(name, call.input) : t("transcript.toolResult")}
      callId={call?.id}
      detail={shortDetail(summary, roots)}
      // A chamada que a linha acima do campo mostra andando fica parada aqui: um sinal só.
      tone={failed ? "error" : running && call && !result && call.id !== inLine ? "running" : undefined}
      compact
    >
      {edit ? (
        // A falha fica dentro da ferramenta, com o diff que não entrou.
        (diffInside || failed || edit.kind === "files") && <ToolEdit preview={edit} />
      ) : call && call.input != null && (
        <CodeBlock
          label={t("transcript.toolInput", { name: call.name })}
          value={isShell && summary ? summary : JSON.stringify(call.input, null, 2)}
          language={isShell ? "bash" : "json"}
        />
      )}
      {fullChars != null && <p className="text-muted-fg text-xs">{t("transcript.outputCut", { total: count(fullChars) })}</p>}
      {result ? (
        <CodeBlock
          label={name == null ? t("transcript.orphanOutput") : t("transcript.toolOutput", { name })}
          value={output || (images?.length ? t("transcript.toolImages.onlyImages", { count: images.length }) : t("transcript.emptyOutput"))}
          language="ansi"
          error={failed}
        />
      ) : (
        <p className="text-muted-fg text-xs">{t(running ? "transcript.waitingOutput" : "transcript.noOutput")}</p>
      )}
      {imagesInside && taskId && images?.length ? <ToolImages taskId={taskId} shots={[{ images, tool: name }]} /> : null}
    </Activity>
  );
});
