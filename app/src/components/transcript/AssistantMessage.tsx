import { createContext, lazy, memo, Suspense, useContext, useRef } from "react";
import type { UIMessage } from "@tanstack/ai";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, BrainIcon, CheckCircle2Icon, LoaderCircleIcon, PanelRightOpenIcon, XCircleIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { agentToolCall } from "@/lib/agent-messages";
import { useMovedWork } from "@/components/SubagentScope";
import { cx } from "@/lib/cx";
import { useUserSettings } from "@/lib/settings-context";
import type { TranscriptLevel } from "@/lib/user-settings";
import { fileChanges, inputFiles, workKind } from "@/lib/work-summary";
import { cost, elapsed, toolSummary } from "@/lib/format";
import { hasOpenPermission, messageText, metadataOf, turnOf, type PermissionEntry } from "@/lib/transcript";
import { Markdown } from "@/components/Content";
import { MessageButtons, TurnFooterButtons } from "@/components/PluginSurfaces";
import { CopyButton } from "@/components/CopyButton";
import { PermissionBlock } from "@/components/PermissionCard";
import { isServiceProposal, proposalOf } from "@/lib/service-proposal";
import { isEditPreview, ToolEdit } from "@/components/EditPreview";
import { ProposalFolder, ServiceProposal } from "@/components/ServiceProposal";
import { PluginReview } from "@/components/PluginReview";
import { pluginToReview } from "@/lib/plugin-review";
import { toolPreview } from "@/lib/permissions";
import { panelsAsText } from "@/lib/agent-panel-text";
import { daemonTool, McpAppConversation, openMcpAppInSidePanel } from "@/lib/mcp-apps";
import { reviewFormOf } from "@/lib/review-form";
import { ReviewFormCard } from "@/components/ReviewFormCard";
import { type AgentLink, MessageTime, type TaskResult, type ToolCall, type ToolResult } from "./transcript-parts";

import { CallInStatusLine } from "@/lib/turn-status";
import { NewDivider, NoticeRow, TurnNotesRow, TechnicalRow } from "./rows";
import { ResultCard, TextPart } from "./ResultCard";
import { SentMessage, SpawnActivity } from "./AgentMessages";
import { Activity, ToolActivity } from "./Activity";
import { groupWork, type PartItem, PartSlot, TurnChanges } from "./WorkGroup";
import type { InlineApps } from "./inline-mcp-apps";
import { McpAppLine } from "./McpAppLine";

const McpAppHost = lazy(() => import("@/components/mcp-apps/McpAppHost"));

/** As interfaces da conversa, pelo id da chamada. */
export const InlineMcpApps = createContext<InlineApps>(new Map());

export const AssistantMessage = memo(function AssistantMessage({
  message,
  newPart,
  running,
  arrived,
  animateNew,
  level,
  result,
  agentLink,
  answerTask,
  docked,
  taskId,
}: {
  message: UIMessage;
  /** A primeira parte que chegou com a pessoa fora da conversa: a linha de novidade entra antes dela. */
  newPart?: number;
  /** A tarefa que roda, quando a mensagem tem pedido de permissão aberto: o cartão responde por ela. */
  answerTask?: string;
  /** O cartão do pedido aberto está no lugar do campo; aqui, só a linha. */
  docked: boolean;
  running: boolean;
  /** A mensagem chegou com a conversa aberta: todas as partes são novas. */
  arrived: boolean;
  animateNew: boolean;
  level: TranscriptLevel;
  /** `whole`: a parte é o resultado inteiro, e não só o painel corrigido dele. */
  result: { part: number; value: TaskResult; whole: boolean } | null;
  agentLink?: AgentLink;
  /** A tarefa da conversa: as imagens das ferramentas vêm da pasta de anexos dela. */
  taskId?: string;
}) {
  const { t } = useTranslation();
  const { toolImages: imagesAt, toolDiffs: diffsAt } = useUserSettings();
  const inlineApps = useContext(InlineMcpApps);
  const conversation = useContext(McpAppConversation);
  const folder = useContext(ProposalFolder);
  const movedWork = useMovedWork();
  const results = new Map<string, ToolResult>();
  for (const p of message.parts) if (p.type === "tool-result") results.set(p.toolCallId, p);
  const calls = new Set(
    message.parts.filter((p): p is ToolCall => p.type === "tool-call").map((p) => p.id),
  );
  const turn = turnOf(message);
  const {
    streaming, parents = {}, fullChars = {}, toolImages = {}, permissions = [], notices = [], turnNotes, scripts = {}, scriptTitles, patches = {}, fullContent = {}, spans = {},
  } = metadataOf(message) ?? {};
  const copyText = panelsAsText(messageText(message));
  // O que o turno mudou nos arquivos, num resumo só no fim do turno (ou da mensagem, quando o histórico não traz o
  // fim, como em sessões locais); só a chamada que falhou fica de fora.
  const changes = turn?.outcome || !running
    ? fileChanges(message.parts.filter((p): p is ToolCall => p.type === "tool-call")
      .map((p) => ({ name: p.name, input: p.input, failed: results.get(p.id)?.state === "error", patch: patches[p.id], full: fullContent[p.id] })))
    : [];
  // As imagens de uma chamada: dentro da ferramenta ou à vista, abaixo dela (`pictures`), pela preferência.
  const imagesInside = imagesAt === "inside";
  const imageProps = (id: string) => ({ images: toolImages[id], taskId, imagesInside });
  const diffsInside = diffsAt === "inside";
  // A linha de uma edição, que abre o diff. A que falhou não mudou nada: fica só dentro da ferramenta. A lista de
  // arquivos de um `file_change` também: o resumo do turno já junta os arquivos.
  const editRow = (call: ToolCall, key: string) => {
    if (diffsInside || results.get(call.id)?.state === "error") return undefined;
    const preview = toolPreview(call.name, call.input, patches[call.id], fullContent[call.id]);
    return isEditPreview(preview) && preview.kind !== "files" ? <ToolEdit key={`edit-${key}`} preview={preview} collapsed /> : undefined;
  };
  // À vista, abaixo da ferramenta (ou do bloco em que ela entrou): as imagens e, com `edits`, a linha de cada edição.
  const lastReview = message.parts.findLast((p) =>
    p.type === "tool-call" && results.get(p.id)?.state === "complete" && daemonTool(p.name, p.input) === "finish_review");
  const lastReviewId = lastReview?.type === "tool-call" ? lastReview.id : undefined;
  // O plugin que o agent instalou e espera ligar: um cartão por plugin, na última instalação da mensagem.
  const reviews = new Map<string, string>();
  if (taskId) for (const [callId, { content }] of results) {
    const plugin = pluginToReview(content);
    if (plugin) reviews.set(plugin, callId);
  }
  const outside = (id: string, key: string, tool?: string, call?: ToolCall, edits = false): Pick<PartItem, "pictures" | "shots"> => {
    const images = toolImages[id];
    const files = call ? inputFiles(call.input) : [];
    const shots = !imagesInside && images?.length ? { images, tool, file: files.length === 1 ? files[0] : undefined } : undefined;
    const edit = call && edits ? editRow(call, key) : undefined;
    // O rascunho de serviço que o daemon conferiu (ADR 0032): o cartão leva ao diálogo preenchido.
    const done = results.get(id);
    const proposal = call && (taskId || folder) && isServiceProposal(call.name, call.input) && done?.state === "complete" ? proposalOf(typeof done.content === "string" ? done.content : undefined) : null;
    if (proposal) return { pictures: <ServiceProposal key={`proposal-${key}`} proposal={proposal} taskId={taskId} cwd={folder} /> };
    const review = [...reviews].filter(([, callId]) => callId === id).map(([plugin]) => <PluginReview key={`plugin-${plugin}`} id={plugin} />);
    if (review.length > 0) return { pictures: <>{review}</>, shots };
    // A ficha que o revisor registrou: só a última, que é a que vale.
    const form = call && id === lastReviewId ? reviewFormOf(call.name, call.input) : null;
    if (form) return { pictures: <ReviewFormCard key={`review-${key}`} form={form} /> };
    return inlineApps.has(id) ? {} : { pictures: edit, shots };
  };
  // A interface (`ui://`) da chamada, ou a linha que diz onde ela está.
  const cardOf = (id: string): PartItem["card"] => {
    const inline = inlineApps.get(id);
    if (!inline || inline.state === "merged") return undefined;
    const { app, input, state, count, control } = inline;
    if (state === "line") return { key: `mcp-app-line-${id}`, node: <McpAppLine app={app} count={count} /> };
    if (state !== "shown") {
      return {
        key: `mcp-app-compact-${id}`,
        node: (
          <div className="border-line bg-muted/30 flex items-center justify-between gap-2 rounded-md border px-3 py-2 text-xs">
            <span className="min-w-0 truncate font-medium">
              {app.title || app.uri}
              <span className="text-muted-fg ml-2 font-normal">· {t(state === "below" ? "plugins.mcpApp.updatedBelow" : "plugins.mcpApp.openAbove")}</span>
            </span>
            {app.kind === "plugin" && (
              <Button
                className="shrink-0"
                onClick={() => openMcpAppInSidePanel(app.sourceId, app.toolResult)}
              >
                <PanelRightOpenIcon aria-hidden className="mr-1.5 size-3.5" />
                {t("plugins.mcpApp.openInSidePanel")}
              </Button>
            )}
          </div>
        ),
      };
    }
    return {
      key: `mcp-app-${id}`,
      node: (
        <Suspense fallback={null}>
          <McpAppHost
            kind={app.kind}
            sourceId={app.sourceId}
            uri={app.uri}
            title={app.title}
            height={520}
            projectId={conversation?.projectId}
            taskId={taskId}
            control={control}
            toolInput={input && typeof input === "object" ? (input as Record<string, unknown>) : undefined}
            toolResult={app.toolResult}
          />
        </Suspense>
      ),
    };
  };
  // O pedido de permissão fica no lugar da chamada que o pediu; sem ela na mensagem, onde chegou.
  const permissionOf = new Map<string, PermissionEntry>();
  for (const p of permissions) if (p.toolUseId && calls.has(p.toolUseId)) permissionOf.set(p.toolUseId, p);
  const loose = new Map<number, PartItem[]>();
  const place = (at: number, item: PartItem) => loose.set(at, [...(loose.get(at) ?? []), item]);
  for (const p of permissions) {
    if (p.toolUseId && permissionOf.get(p.toolUseId) === p) continue;
    place(p.at, { key: `permission-${p.requestId}`, node: <PermissionBlock key={`permission-${p.requestId}`} entry={p} taskId={answerTask} attached={false} docked={docked} /> });
  }
  if (turnNotes) place(0, { key: "turn-notes", node: <TurnNotesRow key="turn-notes" notes={turnNotes} /> });
  for (const n of notices) place(n.at, { key: `notice-${n.seq}`, node: <NoticeRow key={`notice-${n.seq}`} notice={n} /> });
  // Partes a partir desta posição chegaram depois de a mensagem aparecer na tela.
  const firstNew = useRef(arrived ? 0 : message.parts.length);
  const isNew = (index: number) => animateNew && index >= firstNew.current;
  // A resposta sendo escrita ocupa o lugar e a key do texto que vai substituí-la, para o mesmo componente
  // continuar: sem piscar nem animar de novo o que já apareceu.
  const liveText = streaming && !streaming.thinking
    ? <PartSlot key={`text-${message.parts.length}`} at={message.parts.length}>
        <TextPart key={`text-${message.parts.length}`} text={streaming.text} live caret={running} busy />
      </PartSlot>
    : null;

  // Cada parte vira um nó; as de trabalho (ferramentas e raciocínio) levam o que o bloco precisa contar.
  const drawn: PartItem[] = message.parts.map((part, i) => {
    // Partes não têm id próprio; texto e raciocínio só existem pela posição.
    const key = part.type === "tool-call" ? part.id : `${part.type}-${i}`;
    switch (part.type) {
      case "text":
        return {
          key,
          node: i === result?.part
            ? <ResultCard key={key} result={result.value} shown={result.whole ? undefined : part.content} />
            : <TextPart key={key} text={part.content} live={isNew(i)} caret={false} busy={false} />,
        };
      case "thinking":
        // No nível Normal o raciocínio fica de fora; continua no nível Pensamento e no Detalhado.
        // Sem nada na tela, ele também não separa as ferramentas em volta.
        if (level === "normal") return { key, work: "skip" };
        return {
          key,
          work: { name: t("transcript.thinking"), kind: "thinking", failed: false, pending: false },
          node: (
            <Activity key={key} icon={<BrainIcon />} title={t("transcript.thinking")} compact>
              <Markdown text={part.content} className="text-muted-fg" />
            </Activity>
          ),
        };
      case "tool-call": {
        const permission = permissionOf.get(part.id);
        if (permission) {
          // Fora dos grupos de ferramentas: o cartão (ou quem decidiu) fica à vista, com a chamada logo abaixo.
          const done = results.get(part.id);
          return {
            key,
            node: (
              <PermissionBlock key={key} entry={permission} taskId={answerTask} attached docked={docked}>
                <ToolActivity call={part} result={done} running={running} fullChars={fullChars[part.id]} {...imageProps(part.id)} diffInside={diffsInside} patch={patches[part.id]} full={fullContent[part.id]} />
              </PermissionBlock>
            ),
            ...outside(part.id, key, part.name, part, true),
            card: cardOf(part.id),
          };
        }
        const comms = agentToolCall(part.name, part.input);
        if (comms?.kind === "send") {
          return { key, node: <SentMessage key={key} send={comms} result={results.get(part.id)} agentLink={agentLink} /> };
        }
        if (comms?.kind === "spawn") {
          return { key, spawn: { call: part, spawn: comms, result: results.get(part.id) } };
        }
        const done = results.get(part.id);
        const kind = workKind(part.name);
        const each = diffsAt === "each";
        return {
          key,
          work: {
            name: part.name, kind, files: inputFiles(part.input), failed: done?.state === "error", pending: running && !done, input: part.input,
            ...(kind === "command" && { command: toolSummary(part.input) }),
            script: scripts[part.id], patch: patches[part.id], full: fullContent[part.id], span: spans[part.id],
          },
          node: <ToolActivity key={key} call={part} result={done} running={running} fullChars={fullChars[part.id]} {...imageProps(part.id)} diffInside={!each} patch={patches[part.id]} full={fullContent[part.id]} />,
          // Sozinha, a edição já é uma linha: a da ferramenta em cima dela só repetiria o arquivo.
          alone: each || !done ? undefined : editRow(part, key),
          ...outside(part.id, key, part.name, part, each),
          card: cardOf(part.id),
        };
      }
      case "tool-result":
        // A saída de uma chamada aparece dentro dela; só a saída sem chamada vira linha.
        return calls.has(part.toolCallId)
          ? { key, work: "skip" }
          : {
            key,
            work: { name: t("transcript.toolResult"), kind: "other", failed: part.state === "error", pending: false, orphan: true },
            node: <ToolActivity key={key} result={part} running={false} {...imageProps(part.toolCallId)} />,
            ...outside(part.toolCallId, key),
          };
      default:
        return { key };
    }
  });

  drawn.forEach((item, i) => { item.at = i; });

  if (loose.size > 0) {
    const placed = drawn.flatMap((item, i) => [...(loose.get(i) ?? []), item]);
    drawn.splice(0, drawn.length, ...placed, ...(loose.get(message.parts.length) ?? []));
  }

  // O trabalho de um subagente que tem a própria tela não aparece aqui. O dos outros fica dentro do bloco que o abriu; sem
  // esse bloco na mensagem, fica solto.
  const spawns = new Set(drawn.flatMap((item) => (item.spawn ? [item.key] : [])));
  const draw = (item: PartItem): PartItem => {
    if (!item.spawn) return item;
    const own = drawn.filter((other) => other.key !== item.key && parents[other.key] === item.key)
      .map((other) => ({ ...draw(other), at: undefined }));
    const working = running && !item.spawn.result;
    return {
      key: item.key,
      at: item.at,
      node: (
        <SpawnActivity key={item.key} {...item.spawn} running={running} agentLink={agentLink}>
          {own.length > 0 && <div className="border-line ml-2 flex flex-col gap-1 border-l pl-4">{groupWork(own, { liveEnd: working, taskId, titles: scriptTitles })}</div>}
        </SpawnActivity>
      ),
    };
  };
  const items = drawn.filter((item) => !spawns.has(parents[item.key] ?? "") && !movedWork(item.key, parents)).map(draw);
  // Só a chamada que a tela mostra rodando dispensa o "Trabalhando…": a de um subagente com a própria tela não está aqui, e a
  // mensagem a outro agent não tem sinal de andamento.
  const hasPendingTool = running && message.parts.some((p) => p.type === "tool-call" && !results.has(p.id)
    && !movedWork(p.id, parents) && agentToolCall(p.name, p.input)?.kind !== "send");
  // O raciocínio sendo escrito ocupa o lugar do "Trabalhando…".
  const showWorking = running && !turn?.outcome && !streaming && !hasPendingTool && !hasOpenPermission(message);

  return (
    <div className="group flex flex-col gap-2.5">
      {[
        ...groupWork(items, { liveEnd: running && !liveText, taskId, titles: scriptTitles, newPart }),
        liveText && newPart === message.parts.length ? <NewDivider key="new" inside /> : null,
        liveText,
      ]}

      {streaming?.thinking && (
        <div className="text-muted-fg flex flex-col gap-1" aria-live="polite">
          <span className="flex items-center gap-2 text-sm [&_svg]:size-4">
            <BrainIcon aria-hidden className="animate-pulse motion-reduce:animate-none" />
            {t("transcript.thinking")}
          </span>
          {level !== "normal" && <Markdown text={streaming.text} className="text-muted-fg" live />}
        </div>
      )}

      {showWorking && <Working />}

      {level === "detailed" &&
        turn?.technical.map((line) => <TechnicalRow key={line.seq} line={line} />)}

      {level !== "detailed" &&
        // O mesmo erro pode repetir no turno (tentativas): a posição é a chave, e a lista só cresce no fim.
        turn?.errors.map((error, i) => (
          <p key={i} className="text-failed flex items-center gap-2 text-sm">
            <AlertTriangleIcon aria-hidden className="size-4 shrink-0" />
            {error}
          </p>
        ))}

      {turn?.outcome && (
        <div className="flex flex-col gap-1.5">
          <p
            className={cx(
              "flex flex-wrap items-center gap-x-2 gap-y-1 text-sm",
              turn.outcome.isError ? "text-failed" : "text-completed",
            )}
          >
            {turn.outcome.isError ? (
              <XCircleIcon aria-hidden className="size-4" />
            ) : (
              <CheckCircle2Icon aria-hidden className="size-4" />
            )}
            {t(turn.outcome.isError ? "transcript.failed" : "transcript.completed")}
            {turn.outcome.stop && <span>{t(`transcript.stop.${turn.outcome.stop}`)}</span>}
            {turn.outcome.durationMs != null && turn.outcome.durationMs > 0 && (
              <span className="text-muted-fg tabular-nums" title={t("details.reportedDuration")}>
                {elapsed(turn.outcome.durationMs)}
              </span>
            )}
            {turn.outcome.costUsd != null && (
              <span className="text-muted-fg tabular-nums">{cost(turn.outcome.costUsd)}</span>
            )}
          </p>
          <TurnChanges changes={changes} />
        </div>
      )}
      {!turn?.outcome && <TurnChanges changes={changes} />}

      {/* Só no fim: com o agent trabalhando, a hora e o Copiar pareceriam de uma resposta pronta. */}
      {(copyText || message.createdAt) && !streaming && (!running || turn?.outcome) && (
        <div className="text-muted-fg flex items-center gap-2 opacity-70 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          <MessageTime message={message} />
          {copyText && <MessageButtons text={copyText} />}
          {copyText && <TurnFooterButtons text={copyText} />}
          {copyText && <CopyButton text={copyText} label={t("transcript.copyMessage")} />}
        </div>
      )}
    </div>
  );
});

/** **Trabalhando…**, onde a linha acima do campo ainda não diz isso. À parte: o contexto muda a cada comando, e a mensagem não redesenha. */
function Working() {
  const { t } = useTranslation();
  if (useContext(CallInStatusLine).busy) return null;
  return (
    <p role="status" className="text-muted-fg flex items-center gap-2 text-sm">
      <LoaderCircleIcon aria-hidden className="text-running size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
      <span className="av-shimmer">{t("task.turn.working")}</span>
    </p>
  );
}
