import { Fragment, useMemo, useRef, type ReactNode } from "react";
import type { UIMessage } from "@tanstack/ai";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { HourglassIcon, LoaderCircleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { TaskEvent } from "@/api";
import { placeByTime, type TimelineItem } from "@/lib/transcript-extras";
import { useTranscriptWindow } from "@/hooks/use-transcript-window";
import type { NewPoint } from "@/lib/last-seen";
import { useUserSettings } from "@/lib/settings-context";
import { inputFiles } from "@/lib/work-summary";
import { basename } from "@/lib/format";
import type { TranscriptLevel } from "@/lib/user-settings";
import { keys, useTaskPartial } from "@/lib/daemon";
import { resultPlace, withPartial, type TranscriptMessage, hasOpenPermission, metadataOf } from "@/lib/transcript";
import { MarkdownComponents } from "./Content";
import { CopyButton } from "./CopyButton";
import { RewoundRow } from "./RewindMessage";
import { attachmentImage, ImageGallery, type ViewerImage } from "./ImageViewer";
import { ChangeRoots } from "./ChangedFiles";
import { RefusedPanels } from "@/lib/agent-panel";
import { panelsAsText } from "@/lib/agent-panel-text";
import { AgentImageTask, agentMarkdownComponents } from "./AgentImage";
import { toldResults } from "@/lib/command-results";
import { RunFolder, ToldCommands } from "./RunCommand";
import { type AgentLink, MessageId, type TaskResult } from "./transcript/transcript-parts";
import { CliTurnRow, DeliveryRow, NewDivider, PanelFixRow, SectionDivider, WatchedRow } from "./transcript/rows";
import { ResultCard, TextPart } from "./transcript/ResultCard";
import { ChatCommandRow } from "./transcript/ChatCommandRow";
import { TranscriptItem } from "./transcript/TranscriptItem";
import { OpeningMessage } from "./transcript/OpeningMessage";
import { userImages, UserMessage } from "./transcript/UserMessage";
import { AssistantMessage, InlineMcpApps } from "./transcript/AssistantMessage";
import { useInlineMcpApps } from "./transcript/inline-mcp-apps";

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
  /** Onde o agent roda: os blocos de comando das respostas ganham **Executar**, nesta pasta. */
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

// Só a última mensagem muda de identidade enquanto o agent escreve: as outras não são relidas a cada pedaço de texto.
const knownImages = new WeakMap<TranscriptMessage, { taskId: string; images: ViewerImage[] }>();

/** As imagens de uma mensagem que são arquivos da tarefa: as que o usuário anexou e as que as ferramentas devolveram. */
function messageImages(taskId: string, message: TranscriptMessage): ViewerImage[] {
  const before = knownImages.get(message);
  if (before?.taskId === taskId) return before.images;
  const images = readImages(taskId, message);
  knownImages.set(message, { taskId, images });
  return images;
}

function readImages(taskId: string, message: TranscriptMessage): ViewerImage[] {
  const meta = metadataOf(message);
  if (message.role === "user") return userImages(taskId, meta?.attachments ?? []);
  const byCall = meta?.toolImages;
  if (!byCall) return [];
  const inputs = new Map(message.parts.flatMap((p) => (p.type === "tool-call" && byCall[p.id] ? [[p.id, p.input] as const] : [])));
  // As chamadas na ordem da mensagem; as que não estão nela (de um subagente com a própria tela) ficam no fim.
  return [...new Set([...inputs.keys(), ...Object.keys(byCall)])].flatMap((id) => {
    const files = inputFiles(inputs.get(id));
    return byCall[id]!.map((image) => attachmentImage(taskId, image.name, files.length === 1 ? basename(files[0]!) : undefined));
  });
}

/**
 * Isola a atualização do texto ao vivo do restante da tela. `seq`: o último evento que está em `messages`.
 *
 * O texto ao vivo e os eventos são duas consultas. Quando um trecho termina, um aviso atrasado do texto pode redesenhar só isto aqui,
 * com o texto já fora do cache e `messages` ainda sem o evento que o substitui: a conversa encolheria por um instante e daria um salto.
 * Por isso o último texto fica até as mensagens alcançarem o cache.
 */
export function LiveTranscript({ messages, streaming, seq, ...props }: Omit<Props, "messages"> & {
  messages: TranscriptMessage[];
  taskId: string;
  streaming: boolean;
  seq: number;
}) {
  const client = useQueryClient();
  const current = useTaskPartial(props.taskId);
  const shown = useRef(current);
  const behind = () => (client.getQueryData<TaskEvent[]>(keys.events(props.taskId))?.at(-1)?.seq ?? 0) > seq;
  if (current || !behind()) shown.current = current;
  const partial = shown.current;
  const visible = useMemo(() => withPartial(messages, streaming ? partial : null), [messages, streaming, partial]);
  return <Transcript {...props} messages={visible} />;
}

export function Transcript({ messages, running, level: chosen, result, agentLink, taskId, taskLabel, awaiting = 0, animateNew = true, permissionDock = false, roots: rootList, runDir, face, taskFace, extras, windowed = false, openAt, newFrom }: Props) {
  const { t } = useTranslation();
  const { start, list, sentinel, revealAll } = useTranscriptWindow(messages, windowed, openAt);
  // A lista muda de identidade a cada render de quem a monta; pelo texto, o contexto só muda quando as pastas mudam.
  const rootKey = JSON.stringify((rootList ?? []).filter(Boolean));
  const roots = useMemo(() => JSON.parse(rootKey) as string[], [rootKey]);
  const { transcriptLevel: preferred } = useUserSettings();
  const level = chosen ?? preferred;
  // As mensagens que já existiam quando a animação passou a valer (a conversa carregada): não animam.
  const opened = useRef<ReadonlySet<string> | null>(null);
  if (animateNew && opened.current === null) opened.current = new Set(messages.map((m) => m.id));
  const openedIds = opened.current;
  const last = messages.findLast((m) => m.role === "assistant");
  // O resumo costuma ser a última resposta do agent: ela vira o cartão, sem repetir o texto.
  const place = result ? resultPlace(messages, result.text) : null;
  const placed = useMemo(() => placeByTime(messages.map((m) => m.createdAt), extras ?? []), [messages, extras]);
  const images = useMemo(() => (taskId ? messages.flatMap((m) => messageImages(taskId, m)) : []), [messages, taskId]);
  const inlineApps = useInlineMcpApps(messages, taskId);
  // Só muda com um pedido novo: a cada pedaço da resposta, os blocos de comando não se refazem.
  const lastRequest = messages.findLast((m) => m.role === "user")?.id;
  const firstRequest = messages.find((m) => m.role === "user")?.id;
  const latest = useRef(messages);
  latest.current = messages;
  const told = useMemo(() => toldResults(latest.current), [lastRequest]);
  const extrasAt = (index: number) => placed.get(index)?.map((item) => <li key={item.key}>{item.node}</li>);
  return (
    <AgentImageTask value={taskId ?? null}>
      <ImageGallery images={images}>
      <ToldCommands value={told}>
      <RunFolder value={runDir ?? null}>
      <ChangeRoots value={roots}>
      <InlineMcpApps value={inlineApps}>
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
              <TranscriptItem
                id={m.id}
                // A última mensagem e a resposta mais recente ficam fora do `content-visibility: auto`
                // para não atrasar o streaming, pedidos de permissão nem o `scrollIntoView` do resultado.
                resting={index < messages.length - 1 && m.id !== last?.id}
                className={metadataOf(m)?.terminal ? "border-primary/60 border-s-2 ps-3" : undefined}
              >
                {m.id === newFrom?.id && newFrom.part === 0 && <NewDivider />}
                {metadataOf(m)?.section && <SectionDivider section={metadataOf(m)!.section!} />}
                {metadataOf(m)?.deliveries && <DeliveryRow items={metadataOf(m)!.deliveries!} notes={metadataOf(m)!.deliveryNotes} taskLabel={taskLabel} taskFace={taskFace} />}
                {metadataOf(m)?.watched && <WatchedRow items={metadataOf(m)!.watched!} />}
                {metadataOf(m)?.panelFix && <PanelFixRow fix={metadataOf(m)!.panelFix!} />}
                {metadataOf(m)?.cliTurn && <CliTurnRow summary={metadataOf(m)!.cliTurn!.summary} />}
                {m.role === "assistant" && face}
                {m.role === "user" && taskId && m.id === firstRequest ? (
                  <OpeningMessage message={m} agentLink={agentLink} taskId={taskId} />
                ) : m.role === "user" ? (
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
                {metadataOf(m)?.commandRuns?.map((line) => <ChatCommandRow key={line.seq} line={line} />)}
                {metadataOf(m)?.rewound && <RewoundRow files={metadataOf(m)!.rewound!.files} />}
              </TranscriptItem>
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
      </InlineMcpApps>
      </ChangeRoots>
      </RunFolder>
      </ToldCommands>
      </ImageGallery>
    </AgentImageTask>
  );
}
