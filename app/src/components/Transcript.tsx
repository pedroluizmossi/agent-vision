import { Fragment, useMemo, useRef, type ReactNode } from "react";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { HourglassIcon, LoaderCircleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { placeByTime, type TimelineItem } from "@/lib/transcript-extras";
import { cx } from "@/lib/cx";
import { useTranscriptWindow } from "@/hooks/use-transcript-window";
import type { NewPoint } from "@/lib/last-seen";
import { useUserSettings } from "@/lib/settings-context";
import type { TranscriptLevel } from "@/lib/user-settings";
import { useTaskPartial } from "@/lib/daemon";
import { resultPlace, withPartial, type TranscriptMessage, hasOpenPermission, metadataOf } from "@/lib/transcript";
import { MarkdownComponents } from "./Content";
import { CopyButton } from "./CopyButton";
import { RewoundRow } from "./RewindMessage";
import { ToolImageGallery } from "./ToolImages";
import { ChangeRoots } from "./ChangedFiles";
import { RefusedPanels } from "@/lib/agent-panel";
import { panelsAsText } from "@/lib/agent-panel-text";
import { AgentImageTask, agentMarkdownComponents } from "./AgentImage";
import { RunFolder } from "./RunCommand";
import { type AgentLink, MessageId, type TaskResult } from "./transcript/transcript-parts";
import { CliTurnRow, DeliveryRow, NewDivider, PanelFixRow, SectionDivider, WatchedRow } from "./transcript/rows";
import { ResultCard, TextPart } from "./transcript/ResultCard";
import { UserMessage } from "./transcript/UserMessage";
import { AssistantMessage, LatestMcpApps } from "./transcript/AssistantMessage";
import { inlineMcpAppOf } from "@/lib/mcp-apps";
import { useTaskTools } from "@/lib/connections";

export { type TaskResult, RESULT_ID } from "./transcript/transcript-parts";

interface Props {
  messages: ReadonlyArray<UIMessage>;
  running: boolean;
  /** Quanto mostrar; sem valor, a preferência "Detalhe da conversa". */
  level?: TranscriptLevel;
  result?: TaskResult | null;
  /** Sessão ou tarefa de um agent pelo nome que as mensagens usam (`delta`, `team-lead`), para virar link. */
  agentLink?: AgentLink;
  /** Tarefa dona da conversa, para mostrar os anexos dos pedidos. */
  taskId?: string;
  /** Nome de uma subtarefa pelo id, para as linhas de entrega. */
  taskLabel?: (id: string) => string | undefined;
  /** Quantas subtarefas faltam entregar: aparece no fim da conversa. */
  awaiting?: number;
  /**
   * O pedido de permissão aberto vai no lugar do campo da conversa (`Composer`); aqui fica só a linha que diz isso.
   * Sem campo (ou sem esta opção), o cartão aparece na conversa.
   */
  permissionDock?: boolean;
  /**
   * Anima o texto que chega com a conversa aberta (`lib/text-motion.ts`). O que já estava na tela ao abrir
   * aparece parado. Padrão: ligado.
   */
  animateNew?: boolean;
  /** As pastas conhecidas (worktree, repositório, pasta da tarefa ou da sessão): os arquivos mudados aparecem relativos a elas. */
  roots?: ReadonlyArray<string | null | undefined>;
  /** Onde o agent roda: os blocos de comando das respostas ganham **Executar no terminal**, nesta pasta. */
  runDir?: string;
  /** Rosto e nome de quem responde (`TaskFaceLine`), acima de cada resposta. Fica no `li`: a mensagem não muda por ele. */
  face?: ReactNode;
  /** Rosto de uma subtarefa pelo id, para as linhas de entrega. */
  taskFace?: (id: string) => ReactNode;
  /**
   * O que não é evento da conversa mas tem hora (os pedidos a bots), encaixado entre as mensagens pelo horário
   * (`lib/transcript-extras.ts`). Cada item é um `li` próprio: as mensagens não mudam de identidade por causa dele.
   */
  extras?: ReadonlyArray<TimelineItem<ReactNode>>;
  /**
   * Monta só o fim da conversa e traz o resto ao rolar para cima (`hooks/use-transcript-window.ts`). Para telas que
   * abrem no fim; a sessão local abre no começo e monta tudo.
   */
  windowed?: boolean;
  /** Com `windowed`, a mensagem em que a leitura parou: a conversa já abre com ela montada. */
  openAt?: string;
  /** O primeiro trecho que chegou com a pessoa fora da conversa: leva a linha "Novo desde que você saiu". */
  newFrom?: NewPoint;
}

/** Isola a atualização do texto ao vivo do restante da tela. */
export function LiveTranscript({ messages, streaming, ...props }: Omit<Props, "messages"> & {
  messages: TranscriptMessage[];
  taskId: string;
  streaming: boolean;
}) {
  const partial = useTaskPartial(props.taskId);
  const visible = useMemo(() => withPartial(messages, streaming ? partial : null), [messages, streaming, partial]);
  return <Transcript {...props} messages={visible} />;
}

export function Transcript({ messages, running, level: chosen, result, agentLink, taskId, taskLabel, awaiting = 0, animateNew = true, permissionDock = false, roots: rootList, runDir, face, taskFace, extras, windowed = false, openAt, newFrom }: Props) {
  const { t } = useTranslation();
  const { start, list, sentinel, revealAll } = useTranscriptWindow(messages, windowed, openAt);
  // A lista muda de identidade a cada render de quem a monta; pelo texto, o contexto só muda quando as pastas mudam.
  const rootKey = JSON.stringify((rootList ?? []).filter(Boolean));
  const roots = useMemo(() => JSON.parse(rootKey) as string[], [rootKey]);
  const { transcriptLevel: preferred, mcpApps } = useUserSettings();
  const taskTools = useTaskTools(taskId ?? "", Boolean(taskId && mcpApps));
  const level = chosen ?? preferred;
  // As mensagens que já existiam quando a animação passou a valer (a conversa carregada): não animam.
  const opened = useRef<ReadonlySet<string> | null>(null);
  if (animateNew && opened.current === null) opened.current = new Set(messages.map((m) => m.id));
  const openedIds = opened.current;
  const last = messages.findLast((m) => m.role === "assistant");
  // O resumo costuma ser a última resposta do agent: ela vira o cartão, sem repetir o texto.
  const place = result ? resultPlace(messages, result.text) : null;
  const placed = useMemo(() => placeByTime(messages.map((m) => m.createdAt), extras ?? []), [messages, extras]);
  const allToolImages = useMemo(() => {
    const names: string[] = [];
    for (const m of messages) {
      if (m.role === "user") continue;
      const byCall = metadataOf(m)?.toolImages;
      if (!byCall) continue;
      const seen = new Set<string>();
      for (const p of m.parts) {
        if (p.type !== "tool-call" || !byCall[p.id]) continue;
        seen.add(p.id);
        for (const img of byCall[p.id]!) names.push(img.name);
      }
      for (const [id, list] of Object.entries(byCall)) {
        if (seen.has(id)) continue;
        for (const img of list) names.push(img.name);
      }
    }
    return names;
  }, [messages]);
  const latestMcpApps = useMemo(() => {
    const map = new Map<string, string>();
    if (!mcpApps) return map;
    for (const m of messages) {
      if (m.role !== "assistant") continue;
      const doneById = new Map<string, unknown>();
      for (const p of m.parts) {
        if (p.type === "tool-result" && p.state === "complete") doneById.set(p.toolCallId, p.content);
      }
      for (const p of m.parts) {
        if (p.type !== "tool-call" || !doneById.has(p.id)) continue;
        const app = inlineMcpAppOf(p.name, doneById.get(p.id), taskTools.data?.tools);
        if (app) map.set(app.dedupeKey, p.id);
      }
    }
    return map;
  }, [messages, mcpApps, taskTools.data?.tools]);
  const extrasAt = (index: number) => placed.get(index)?.map((item) => <li key={item.key}>{item.node}</li>);
  return (
    <AgentImageTask value={taskId ?? null}>
      <ToolImageGallery taskId={taskId} names={allToolImages}>
      <RunFolder value={runDir ?? null}>
      <ChangeRoots value={roots}>
      <LatestMcpApps value={latestMcpApps}>
      <MarkdownComponents value={agentMarkdownComponents}>
        <ol ref={list} className="flex flex-col gap-6" aria-label={t("transcript.label")}>
          {start > 0 ? (
            <li ref={sentinel} className="flex justify-center">
              <Button onClick={revealAll} className="text-muted-fg h-auto border-transparent bg-transparent px-2 py-1 text-xs shadow-none">
                {t("transcript.showEarlier", { count: start })}
              </Button>
            </li>
          ) : extrasAt(-1)}
          {messages.map((m, index) => index < start ? null : (
            <Fragment key={m.id}>
              <li
                data-message={m.id}
                className={cx(
                  metadataOf(m)?.terminal && "border-primary/60 border-s-2 ps-3",
                  // A última mensagem e a resposta mais recente ficam fora do `content-visibility: auto`
                  // para não atrasar o streaming, pedidos de permissão nem o `scrollIntoView` do resultado.
                  index < messages.length - 1 && m.id !== last?.id && "av-transcript-item",
                )}
              >
                {m.id === newFrom?.id && newFrom.part === 0 && <NewDivider />}
                {metadataOf(m)?.section && <SectionDivider section={metadataOf(m)!.section!} />}
                {metadataOf(m)?.deliveries && <DeliveryRow items={metadataOf(m)!.deliveries!} taskLabel={taskLabel} taskFace={taskFace} />}
                {metadataOf(m)?.watched && <WatchedRow items={metadataOf(m)!.watched!} />}
                {metadataOf(m)?.panelFix && <PanelFixRow fix={metadataOf(m)!.panelFix!} />}
                {metadataOf(m)?.cliTurn && <CliTurnRow summary={metadataOf(m)!.cliTurn!.summary} />}
                {m.role === "assistant" && face}
                {m.role === "user" ? (
                  <UserMessage message={m} agentLink={agentLink} taskId={taskId} />
                ) : (
                  <MessageId value={m.id}><RefusedPanels value={metadataOf(m)?.panelRefused ?? null}>
                    <AssistantMessage
                      message={m}
                      newPart={m.id === newFrom?.id && newFrom.part > 0 ? newFrom.part : undefined}
                      running={running && m.id === last?.id}
                      arrived={openedIds !== null && !openedIds.has(m.id)}
                      animateNew={openedIds !== null}
                      level={level}
                      agentLink={agentLink}
                      taskId={taskId}
                      // Só a mensagem com pedido aberto recebe a tarefa: as outras não mudam de props e o `memo` vale.
                      // Só o turno em andamento (a última resposta) responde: pedido aberto de um turno anterior ficou sem decisão.
                      answerTask={running && taskId && m.id === last?.id && hasOpenPermission(m) ? taskId : undefined}
                      docked={permissionDock}
                      result={m.id === place?.id && !result?.reply ? { part: place.part, value: result!, whole: place.whole } : null}
                    />
                  </RefusedPanels></MessageId>
                )}
                {metadataOf(m)?.rewound && <RewoundRow files={metadataOf(m)!.rewound!.files} />}
              </li>
              {extrasAt(index)}
            </Fragment>
          ))}
          {result && !place && (
            <li>
              <MessageId value={last?.id ?? null}>
              {result.reply ? (
                <div className="flex flex-col gap-2.5">
                  <TextPart text={result.text} live={false} caret={false} busy={false} />
                  <CopyButton text={panelsAsText(result.text)} label={t("transcript.copyMessage")} className="self-start" />
                </div>
              ) : <ResultCard result={result} />}
              </MessageId>
            </li>
          )}
          {awaiting > 0 && (
            <li role="status" className="text-waiting flex items-center gap-2 text-sm">
              <HourglassIcon aria-hidden className="size-3.5 shrink-0" /> {t("transcript.awaiting", { count: awaiting })}
            </li>
          )}
          {running && messages.at(-1)?.role === "user" && !metadataOf(messages.at(-1)!)?.streaming && (
            <li role="status" className="text-muted-fg flex items-center gap-2 text-sm">
              <LoaderCircleIcon aria-hidden className="text-running size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
              <span className="av-shimmer">
                {t(messages.some((m) => m.role === "assistant") ? "transcript.replying" : "transcript.starting")}
              </span>
            </li>
          )}
        </ol>
      </MarkdownComponents>
      </LatestMcpApps>
      </ChangeRoots>
      </RunFolder>
      </ToolImageGallery>
    </AgentImageTask>
  );
}
