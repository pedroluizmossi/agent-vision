// O trabalho do turno: ferramentas agrupadas e o resumo dos arquivos mudados.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRightIcon, FilePenIcon, LoaderCircleIcon, WrenchIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { AgentToolCall } from "@/lib/agent-messages";
import { cx } from "@/lib/cx";
import { useUserSettings } from "@/lib/settings-context";
import { workCounts, type FileChange, type WorkKind } from "@/lib/work-summary";
import { ChangedFilesList, ChangedFilesTotals } from "@/components/ChangedFiles";
import { NewDivider } from "./rows";
import type { ToolCall, ToolResult } from "./transcript-parts";

type WorkInfo = { name: string; kind: WorkKind; files?: string[]; failed: boolean; pending: boolean };

/**
 * Os arquivos que o turno mudou, num único resumo recolhido por turno (também o do Codex, que manda um
 * `file_change` por edição): abre a lista com as linhas a mais e a menos de cada arquivo. O diff de cada edição
 * fica na chamada dela.
 */
export function TurnChanges({ changes }: { changes: FileChange[] }) {
  if (changes.length === 0) return null;
  return (
    <Collapsible className="border-line rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <FilePenIcon aria-hidden className="size-3.5 shrink-0" />
        <ChangedFilesTotals changes={changes} />
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ChangedFilesList changes={changes} className="border-line border-t px-3" />
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** "Rodou 2 comandos, editou 1 arquivo": o que o bloco fez, com a primeira letra maiúscula. */
function useWorkSummary() {
  const { t } = useTranslation();
  return (calls: WorkInfo[]) => {
    const text = workCounts(calls).map(({ kind, count: n }) => t(`transcript.work.${kind}`, { count: n })).join(", ");
    return text.charAt(0).toLocaleUpperCase() + text.slice(1);
  };
}
/** Uma parte da mensagem já desenhada; `work` marca ferramentas e raciocínio ("skip": saída já mostrada). */
export type PartItem = {
  key: string;
  /** A posição da parte na mensagem; sem ela, o item não ganha `PartSlot` (dentro do bloco de um subagente). */
  at?: number;
  node?: React.ReactNode;
  work?: WorkInfo | "skip";
  /** Abriu um subagente: o bloco é desenhado depois, com o trabalho dele dentro. */
  spawn?: { call: ToolCall; spawn: Extract<AgentToolCall, { kind: "spawn" }>; result?: ToolResult };
  /** Imagens que a ferramenta devolveu, à vista abaixo dela (ou do bloco em que ela entrou), mesmo fechado. */
  pictures?: React.ReactNode;
};

/**
 * Diz que parte da mensagem está ali (a última, num bloco), para saber o que já passou pela tela (`lib/last-seen.ts`).
 * Sem caixa própria: o espaço entre as partes continua o da mensagem.
 */
export function PartSlot({ at, children }: { at: number; children: React.ReactNode }) {
  return <div data-part={at} className="contents">{children}</div>;
}

/**
 * Junta as partes de trabalho seguidas (duas ou mais) num [`WorkGroup`], para o texto do agent não se perder
 * entre as chamadas. `liveEnd`: a mensagem está rodando e o último bloco é o trabalho atual. `newPart`: a linha de
 * novidade entra antes desta parte, e separa em dois o bloco que ela corta.
 */
export function groupWork(items: PartItem[], liveEnd: boolean, newPart?: number): React.ReactNode[] {
  const out: React.ReactNode[] = [];
  let run: (PartItem & { work: WorkInfo })[] = [];
  let marked = newPart === undefined;
  const push = (item: PartItem) => {
    if (item.at === undefined) out.push(item.node, item.pictures);
    else out.push(<PartSlot key={item.key} at={item.at}>{item.node}{item.pictures}</PartSlot>);
  };
  const flush = (live: boolean) => {
    if (run.length >= 2) {
      const key = `work-${run[0]!.key}`;
      push({
        key,
        at: run.at(-1)!.at,
        node: (
          <WorkGroup key={key} calls={run.map((item) => item.work)} live={live}>
            {run.map((item) => item.node)}
          </WorkGroup>
        ),
        pictures: run.some((item) => item.pictures) ? run.map((item) => item.pictures) : undefined,
      });
    } else {
      run.forEach(push);
    }
    run = [];
  };
  for (const item of items) {
    if (item.work === "skip") continue;
    if (!item.node && !item.pictures) {
      flush(false);
      continue;
    }
    if (!marked && item.at !== undefined && item.at >= newPart!) {
      flush(false);
      out.push(<NewDivider key="new" inside />);
      marked = true;
    }
    if (item.work) {
      run.push(item as PartItem & { work: WorkInfo });
      continue;
    }
    flush(false);
    push(item);
  }
  flush(liveEnd);
  return out;
}

/**
 * Bloco de chamadas de ferramenta seguidas: uma linha com o que fizeram, quais foram e quantas falharam. Fica
 * fechado (ou aberto, pela preferência "Ferramentas na conversa"); o bloco do trabalho atual abre sozinho
 * enquanto a tarefa roda. Abrir ou fechar à mão vale até sair da tela.
 */
function WorkGroup({ calls, live, children }: { calls: WorkInfo[]; live: boolean; children: React.ReactNode }) {
  const { t } = useTranslation();
  const summary = useWorkSummary();
  const { toolGroups } = useUserSettings();
  const [manual, setManual] = useState<boolean | null>(null);
  const open = manual ?? (live || toolGroups === "expanded");
  const counts = new Map<string, number>();
  for (const call of calls) counts.set(call.name, (counts.get(call.name) ?? 0) + 1);
  const names = [...counts].map(([name, n]) => (n > 1 ? `${name} ×${n}` : name)).join(" · ");
  const failed = calls.filter((call) => call.failed).length;
  const pending = calls.some((call) => call.pending);
  return (
    <Collapsible open={open} onOpenChange={(next) => setManual(next)}>
      <CollapsibleTrigger
        className="text-muted-fg hover:text-fg flex h-auto min-h-6 max-w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 py-0.5 text-left text-xs [&_svg]:size-3.5 [&_svg]:shrink-0"
      >
        <ChevronRightIcon aria-hidden className={cx("transition-transform", open && "rotate-90")} />
        <WrenchIcon aria-hidden />
        <span className="text-fg/80 shrink-0 font-medium">{summary(calls)}</span>
        <span className="min-w-0 truncate font-mono">{names}</span>
        {failed > 0 && <span className="text-failed shrink-0">{t("transcript.workGroupFailed", { count: failed })}</span>}
        {pending && <LoaderCircleIcon aria-hidden className="text-running shrink-0 animate-spin motion-reduce:animate-none" />}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-1">
          <div className="border-line ml-1.5 flex flex-col gap-0.5 border-l pl-3">
            {children}
          </div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
