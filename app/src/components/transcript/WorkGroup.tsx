// O trabalho do turno: ferramentas agrupadas e o resumo dos arquivos mudados.

import { Fragment, useContext, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronRightIcon, FilePenIcon, FilePlusIcon, FilesIcon, LoaderCircleIcon, ScrollTextIcon, TerminalIcon, WrenchIcon,
} from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { AgentToolCall } from "@/lib/agent-messages";
import { cx } from "@/lib/cx";
import { useUserSettings } from "@/lib/settings-context";
import { CallInStatusLine } from "@/lib/turn-status";
import { toolLabel } from "@/lib/tool-label";
import { useRevealed } from "@/lib/transcript-reveal";
import type { ContentSize, ToolPatch } from "@/bindings/core";
import { elapsed } from "@/lib/format";
import { toolPreview } from "@/lib/permissions";
import { alikeCommands, isStep, shortDetail, stepsOf, type Step } from "@/lib/work-steps";
import { changePath, fileChanges, sumFileChangeLines, workCounts, type FileChange, type WorkKind } from "@/lib/work-summary";
import { ChangedFilesList, ChangedFilesTotals, ChangeRoots } from "@/components/ChangedFiles";
import { isEditPreview, ToolEdit } from "@/components/EditPreview";
import { FileLineCounts } from "@/components/FileLineCounts";
import { ToolImages, type ToolShots } from "@/components/ToolImages";
import { NewDivider } from "./rows";
import type { ToolCall, ToolResult } from "./transcript-parts";

type WorkInfo = {
  name: string;
  kind: WorkKind;
  files?: string[];
  failed: boolean;
  pending: boolean;
  /** Uma saída sem a chamada dela na mensagem. */
  orphan?: boolean;
  input?: unknown;
  /** O comando inteiro, nas ferramentas que rodam um. */
  command?: string;
  script?: string;
  patch?: ToolPatch;
  /** O tamanho do arquivo escrito, quando a conversa só guarda o começo dele. */
  full?: ContentSize;
  span?: { start: string; end?: string };
};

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
  return (all: WorkInfo[]) => {
    // O que não diz o que foi feito sai da conta, se sobrar algo: o script em si (contam as chamadas dele), o raciocínio e
    // a saída sem chamada.
    const told = all.filter((call) => call.kind !== "thinking" && !call.orphan && !(call.script && call.name === "REPL"));
    const calls = told.length > 0 ? told : all;
    const text = workCounts(calls).map(({ kind, count: n }) => {
      const words = t(`transcript.work.${kind}`, { count: n });
      if (kind !== "other") return words;
      // As outras ferramentas só se reconhecem pelo nome.
      return `${words} (${[...new Set(calls.filter((call) => call.kind === "other").map((call) => toolLabel(call.name, call.input)))].join(", ")})`;
    }).join(", ");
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
  /** O que mostrar no lugar de `node` quando a chamada fica sozinha, fora de um bloco. */
  alone?: React.ReactNode;
  /** Abriu um subagente: o bloco é desenhado depois, com o trabalho dele dentro. */
  spawn?: { call: ToolCall; spawn: Extract<AgentToolCall, { kind: "spawn" }>; result?: ToolResult };
  /** O que fica à vista abaixo da ferramenta (ou do bloco em que ela entrou), mesmo fechado: a edição, o rascunho de serviço. */
  pictures?: React.ReactNode;
  /** Imagens que a ferramenta devolveu, também à vista: as de um bloco ficam juntas, lado a lado. */
  shots?: ToolShots;
  /** A interface (`ui://`) da chamada, abaixo dela ou do bloco. A chave é só dela: ver [`groupWork`]. */
  card?: { key: string; node: React.ReactNode };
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
 * entre as chamadas. `liveEnd`: a mensagem está rodando e o último bloco é o trabalho atual. `titles`: o que faz cada script.
 * `newPart`: a linha de novidade entra antes desta parte, e separa em dois o bloco que ela corta. `taskId`: de onde vêm as imagens.
 *
 * O `card` sai ao lado da chamada ou do bloco, nunca dentro: a chamada muda de caixa ao entrar num bloco, e a interface, que é um
 * iframe, recomeçaria do zero.
 */
export function groupWork(items: PartItem[], { liveEnd, taskId, titles, newPart }: {
  liveEnd: boolean;
  taskId?: string;
  titles?: Record<string, string>;
  newPart?: number;
}): React.ReactNode[] {
  const out: React.ReactNode[] = [];
  let run: WorkItem[] = [];
  let marked = newPart === undefined;
  const push = (item: PartItem, cards = item.card ? [item.card] : [], shots = item.shots ? [item.shots] : []) => {
    const images = taskId && shots.length > 0 ? <ToolImages key={`images-${item.key}`} taskId={taskId} shots={shots} /> : undefined;
    if (item.at === undefined) out.push(item.node, item.pictures, images);
    else out.push(<PartSlot key={item.key} at={item.at}>{item.node}{item.pictures}{images}</PartSlot>);
    for (const { key, node } of cards) {
      out.push(item.at === undefined ? <Fragment key={key}>{node}</Fragment> : <PartSlot key={key} at={item.at}>{node}</PartSlot>);
    }
  };
  const flush = (live: boolean) => {
    if (run.length >= 2) {
      const key = `work-${run[0]!.key}`;
      push({
        key,
        at: run.at(-1)!.at,
        node: <WorkGroup key={key} items={run} live={live} titles={titles} />,
        pictures: run.some((item) => item.pictures) ? run.map((item) => item.pictures) : undefined,
      }, run.flatMap((item) => item.card ?? []), run.flatMap((item) => item.shots ?? []));
    } else {
      run.forEach((item) => push({ ...item, node: item.alone ?? item.node }));
    }
    run = [];
  };
  for (const item of items) {
    if (item.work === "skip") continue;
    if (!item.node && !item.pictures && !item.shots) {
      flush(false);
      continue;
    }
    if (!marked && item.at !== undefined && item.at >= newPart!) {
      flush(false);
      out.push(<NewDivider key="new" inside />);
      marked = true;
    }
    if (item.work) {
      run.push(item as WorkItem);
      continue;
    }
    flush(false);
    push(item);
  }
  flush(liveEnd);
  return out;
}

type WorkItem = PartItem & { work: WorkInfo };

/** Uma linha que abre o que tem dentro. Sem `open`, ela mesma guarda se está aberta. */
function Fold({ open: controlled, onOpenChange, calls = [], head, children }: {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** As chamadas de dentro: ir até uma delas abre a linha. */
  calls?: string[];
  head: ReactNode;
  children: ReactNode;
}) {
  const [own, setOwn] = useState(false);
  const change = onOpenChange ?? setOwn;
  useRevealed(calls, () => change(true));
  return (
    <Collapsible open={controlled ?? own} onOpenChange={change}>
      <CollapsibleTrigger
        className="text-muted-fg hover:text-fg group flex h-auto min-h-6 w-full min-w-0 items-center gap-2 rounded-md border-0 bg-transparent px-0 py-0.5 text-start text-xs [&_svg]:size-3.5 [&_svg]:shrink-0"
      >
        <ChevronRightIcon aria-hidden className="transition-transform group-data-open:rotate-90" />
        {head}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="pt-1">
          <div className="border-line ml-1.5 flex flex-col gap-0.5 border-l pl-3">{children}</div>
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

const Spinner = () => <LoaderCircleIcon aria-hidden className="text-running animate-spin motion-reduce:animate-none" />;

function Failed({ calls }: { calls: WorkInfo[] }) {
  const { t } = useTranslation();
  const failed = calls.filter((call) => call.failed).length;
  return failed > 0 ? <span className="text-failed shrink-0">{t("transcript.workGroupFailed", { count: failed })}</span> : null;
}

/** Quanto tempo as chamadas levaram, da primeira a começar à última a acabar; `null` se foi menos de um segundo. */
function spent(calls: WorkInfo[]): number | null {
  const starts = calls.flatMap((call) => (call.span ? [Date.parse(call.span.start)] : []));
  const ends = calls.flatMap((call) => (call.span?.end ? [Date.parse(call.span.end)] : []));
  if (starts.length === 0 || ends.length === 0) return null;
  const ms = Math.max(...ends) - Math.min(...starts);
  return ms >= 1000 ? ms : null;
}

const editCalls = (calls: WorkInfo[]) => calls.map(({ name, input, failed, patch, full }) => ({ name, input, failed, patch, full }));

/** Os arquivos que o bloco mudou, um por linha com as edições somadas: cada um abre os diffs dele, em ordem. */
function EditedFiles({ calls }: { calls: WorkInfo[] }) {
  const { t } = useTranslation();
  const roots = useContext(ChangeRoots);
  const changes = fileChanges(editCalls(calls));
  if (changes.length === 0) return null;
  const previews = calls.flatMap((call) => {
    if (call.failed || call.kind !== "edit") return [];
    const preview = toolPreview(call.name, call.input, call.patch, call.full);
    return isEditPreview(preview) && preview.kind !== "files" ? [preview] : [];
  });
  const rows = changes.map((change) => {
    const own = previews.filter((preview) => preview.path === change.path);
    const wrote = own.length > 0 && own.every((preview) => preview.kind === "write");
    const head = (
      <>
        {wrote ? <FilePlusIcon aria-hidden /> : <FilePenIcon aria-hidden />}
        <code className="text-fg/80 min-w-0 truncate font-mono" title={change.path}>{changePath(change.path, roots)}</code>
        <FileLineCounts {...change} />
        {own.length > 1 && <span className="shrink-0">{t("transcript.step.edits", { count: own.length })}</span>}
      </>
    );
    return (
      <section key={change.path} aria-label={t(wrote ? "transcript.edit.wrote" : "transcript.edit.edited", { path: change.path })}>
        {own.length > 0
          ? <Fold head={head}>{own.map((preview, i) => <ToolEdit key={i} preview={preview} bare />)}</Fold>
          // O Codex conta as linhas, mas não manda o diff.
          : <p className="text-muted-fg flex min-h-6 min-w-0 items-center gap-2 text-xs [&_svg]:size-3.5 [&_svg]:shrink-0">{head}</p>}
      </section>
    );
  });
  if (rows.length === 1) return rows[0];
  return <Fold head={<><FilesIcon aria-hidden /><ChangedFilesTotals changes={changes} /></>}>{rows}</Fold>;
}

/** As chamadas em andamento, sem a que a linha acima do campo já mostra: o comando e o sinal dela não se repetem aqui. */
function usePendingHere(items: WorkItem[]): WorkInfo[] {
  const inLine = useContext(CallInStatusLine).call;
  return items.filter((item) => item.work.pending && item.key !== inLine).map((item) => item.work);
}

/** As chamadas, com os comandos que só mudam nos argumentos numa linha só. */
function Calls({ items }: { items: WorkItem[] }) {
  const roots = useContext(ChangeRoots);
  const pending = usePendingHere(items);
  return alikeCommands(items.map((item) => ({ item, command: item.work.command }))).map((entry) => {
    if (!Array.isArray(entry)) return <Fragment key={entry.item.key}>{entry.item.node}</Fragment>;
    const calls = entry.map(({ item }) => item.work);
    return (
      <Fold
        key={`alike-${entry[0]!.item.key}`}
        calls={entry.map(({ item }) => item.key)}
        head={
          <>
            {calls.some((call) => pending.includes(call)) ? <Spinner /> : <TerminalIcon aria-hidden />}
            <span className="text-fg/80 shrink-0">{calls[0]!.name}</span>
            <span className="min-w-0 truncate font-mono">{shortDetail(calls[0]!.command!, roots)}</span>
            <span className="shrink-0 tabular-nums">×{entry.length}</span>
            <Failed calls={calls} />
          </>
        }
      >
        {entry.map(({ item }) => <Fragment key={item.key}>{item.node}</Fragment>)}
      </Fold>
    );
  });
}

/** Um script do agent: o que ele faz, nas palavras do agent, e as chamadas de dentro dele. */
function ScriptStep({ step }: { step: Step<{ item: WorkItem }> }) {
  const { t } = useTranslation();
  const summary = useWorkSummary();
  const items = step.items.map(({ item }) => item);
  const pending = usePendingHere(items);
  const calls = items.map((item) => item.work);
  return (
    <Fold
      calls={items.map((item) => item.key)}
      head={
        <>
          {pending.length > 0 ? <Spinner /> : <ScrollTextIcon aria-hidden />}
          <span className="text-fg/80 min-w-0 truncate" title={step.title}>{step.title ?? summary(calls)}</span>
          <Failed calls={calls} />
          <span className="ms-auto shrink-0 tabular-nums">{t("transcript.step.calls", { count: calls.length })}</span>
        </>
      }
    >
      <Calls items={items} />
    </Fold>
  );
}

/**
 * Bloco de chamadas de ferramenta seguidas: uma linha com o que fizeram, as linhas que mudaram, quantas falharam e
 * quanto levou. Aberto, mostra os arquivos mudados e depois os passos (os scripts do Code Mode) ou as chamadas. Enquanto
 * a tarefa roda, a linha do trabalho atual diz o passo e o comando de agora, em vez de crescer. A preferência
 * "Ferramentas na conversa" abre todos ou só o atual. Abrir ou fechar à mão vale até sair da tela.
 */
function WorkGroup({ items, live, titles }: { items: WorkItem[]; live: boolean; titles?: Record<string, string> }) {
  const summary = useWorkSummary();
  const roots = useContext(ChangeRoots);
  const { toolGroups, toolDiffs } = useUserSettings();
  const [manual, setManual] = useState<boolean | null>(null);
  const open = manual ?? (toolGroups === "expanded" || (toolGroups === "live" && live));
  const calls = items.map((item) => item.work);
  const parts = stepsOf(items.map((item) => ({ item, script: item.work.script })), titles);
  const steps = parts.filter(isStep);
  const only = parts.length === 1 ? steps[0] : undefined;
  const pending = usePendingHere(items);
  const now = live ? pending.at(-1) ?? calls.findLast((call) => call.pending) ?? calls.at(-1) : undefined;
  const title = now ? steps.find((step) => step.id === now.script)?.title : only?.title;
  const detail = now && pending.includes(now) ? now.command ?? now.files?.[0] : undefined;
  const lines = sumFileChangeLines(fileChanges(editCalls(calls)));
  const time = live ? null : spent(calls);
  const loose = parts.flatMap((part) => (isStep(part) ? [] : [part.item]));
  return (
    <Fold
      open={open}
      onOpenChange={setManual}
      calls={items.map((item) => item.key)}
      head={
        <>
          {/* Sem chamada pendente, quem diz que o turno segue é o "Trabalhando…" abaixo do bloco. */}
          {pending.length > 0 ? <Spinner /> : <WrenchIcon aria-hidden />}
          <span className={cx("text-fg/80 truncate font-medium", detail && !title ? "min-w-0 shrink-0 max-w-[60%]" : "min-w-0")} title={title}>
            {title ?? summary(calls)}
          </span>
          {detail
            ? <span className="min-w-0 flex-1 truncate font-mono">{shortDetail(detail, roots)}</span>
            : title && <span className="min-w-0 shrink-[4] truncate">{summary(calls)}</span>}
          {lines.added != null && <FileLineCounts {...lines} />}
          <Failed calls={calls} />
          {time != null && <span className="ms-auto shrink-0 tabular-nums">{elapsed(time)}</span>}
        </>
      }
    >
      {toolDiffs === "block" && <EditedFiles calls={calls} />}
      {only ? <Calls items={items} />
        : steps.length === 0 ? <Calls items={loose} />
        : parts.map((part) => (isStep(part)
          ? <ScriptStep key={`step-${part.id}`} step={part} />
          : <Fragment key={part.item.key}>{part.item.node}</Fragment>))}
    </Fold>
  );
}
