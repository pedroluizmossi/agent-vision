// O que ocupa o contexto da conversa: a seção do painel Detalhes, o resumo no anel de uso e as duas saídas (compactar e começar outro
// chat). Fechado, nada é buscado nem montado. Abertos, painel e anel dividem a mesma busca (`useConversationContext`).
import { useMemo, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { ArchiveIcon, InfoIcon, MessageSquarePlusIcon, TriangleAlertIcon } from "lucide-react";
import { AGENT_LABEL, isIdle, isSettled, type ContextTurn, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { canResume } from "@/lib/bulk";
import { contextFill } from "@/lib/compaction";
import { useContextAsk, useContextOpen } from "@/lib/context-details";
import { CONTEXT_TONE } from "@/lib/context-tone";
import { cx } from "@/lib/cx";
import { useAgentFeature, useAgents, useConversationContext, useProjects, useSendMessage } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { commandsOf } from "@/lib/slash-commands";
import { awaitsComposition, compositionGap, contextShares, type ContextShare } from "@/lib/usage-context";
import { compact } from "@/lib/usage-format";
import { Share } from "./ContextTurns";
import { ConversationContextChart } from "./ConversationContextChart";
import { ContextMeter } from "./DetailSections";
import { Disclosure } from "./Disclosure";
import { PlainButton } from "./PlainButton";
import { Confirm } from "./ReviewDialog";

/** Itens de cada tipo no painel, que é estreito; a tela Uso mostra mais. */
const ITEMS = 4;
/** Tipos no anel, antes de "Outros N tipos". */
const TOP = 3;

const sum = (shares: ContextShare[]) => shares.reduce((total, share) => total + share.tokens, 0);

/** A conversa vista por dentro. Sem `enabled`, não busca nada. */
function useContextView(task: Task, enabled: boolean) {
  const agents = useAgents().data;
  const informs = useAgentFeature()(task.agent, "context_breakdown");
  const { data, dataUpdatedAt, isError, isFetching, refetch } = useConversationContext(task.id, enabled, informs);
  const turns = enabled ? data?.turns : undefined;
  const last = turns?.at(-1);
  // O turno acaba antes de a CLI dizer a composição: até ela chegar, fica a do turno anterior, com o número dele.
  const waiting = informs && awaitsComposition(last, dataUpdatedAt);
  const known = useRef<ContextTurn>(undefined);
  if (last?.groups?.length) known.current = last;
  const turn = waiting && known.current?.task_id === task.id ? known.current : last;
  const ready = !!turns && !!agents && !(waiting && !turn?.groups);
  const shares = useMemo(() => contextShares(turn?.groups ?? []), [turn]);
  return {
    turns, turn, shares, refetch,
    state: ready ? "ready" as const : isError && !isFetching && !turns ? "error" as const : "loading" as const,
    gap: ready ? compositionGap(turn, informs) : null,
    /** O que não é mensagem, para a barra. Só com a composição na mão. */
    rest: shares.length ? sum(shares.filter((share) => share.kind !== "messages")) : undefined,
  };
}

/** A barra do contexto e, embaixo, "Composição do contexto", que começa fechado. */
export function ConversationContext({ task, messages }: { task: Task; messages: ReadonlyArray<UIMessage> }) {
  const { t } = useTranslation();
  const [open, setOpen] = useContextOpen(task.id);
  const view = useContextView(task, open);
  const section = useRef<HTMLDivElement>(null);
  useContextAsk(task.id, "section", () => requestAnimationFrame(() => {
    section.current?.scrollIntoView?.({ block: "nearest" });
    section.current?.querySelector<HTMLElement>("[aria-expanded]")?.focus({ preventScroll: true });
  }));
  return (
    <>
      <ContextMeter task={task} rest={view.rest} />
      {task.context && (
        <div ref={section}>
          <Disclosure open={open} onOpenChange={setOpen} triggerClassName="items-center px-0 py-1 text-xs font-semibold" summary={t("task.context.what")}>
            <div className="flex flex-col gap-3 pt-1 text-xs"><Occupied task={task} messages={messages} view={view} /></div>
          </Disclosure>
        </div>
      )}
    </>
  );
}

type View = ReturnType<typeof useContextView>;

function Occupied({ task, messages, view }: { task: Task; messages: ReadonlyArray<UIMessage>; view: View }) {
  const { t } = useTranslation();
  const { state, turn, turns, shares, gap } = view;
  const offered = useCompactOffered(messages);
  const tone = CONTEXT_TONE[contextFill(task.context)?.level ?? "ok"];
  if (state === "loading") return (
    <div role="status" className="flex flex-col gap-3">
      <p className="text-muted-fg">{t("task.context.loadingWhat")}</p>
      {["w-1/3", "w-1/4", "w-1/6", "w-2/5"].map((width) => (
        <span key={width} aria-hidden className="flex flex-col gap-1.5 motion-safe:animate-pulse">
          <span className="flex justify-between"><span className={cx("bg-muted h-3", width)} /><span className="bg-muted h-3 w-1/4" /></span>
          <span className="bg-muted h-1" />
        </span>
      ))}
    </div>
  );
  if (state === "error") return <Failed retry={view.refetch} />;
  const total = sum(shares);
  return (
    <>
      {gap ? <Gap task={task} gap={gap} /> : (
        <>
          <p className="text-muted-fg">{t("task.context.estimateSum", { agent: AGENT_LABEL[task.agent], turn: turn!.turn, total: compact(total) })}</p>
          {/* Outro turno começa com os tipos fechados. */}
          <ul key={turn!.turn} aria-label={t("task.context.what")} className="text-fg flex flex-col gap-2">
            {shares.map((share) => <Share key={share.kind} plain share={share} total={total} items={ITEMS} bar={share.kind === "messages" ? tone.bar : tone.rest} />)}
          </ul>
        </>
      )}
      {!gap && offered && <p className="text-muted-fg">{t("task.context.compactHint")}</p>}
      <ContextActions task={task} compact={offered} />
      <ConversationContextChart turns={turns!} dot={tone.bar} />
    </>
  );
}

/** O resumo no anel de uso. `onDetails`: abre a seção no painel; `onLeave`: fecha o popover antes de sair dele. */
export function ContextSummary({ task, messages, onDetails, onLeave }: {
  task: Task; messages: ReadonlyArray<UIMessage>; onDetails: () => void; onLeave: () => void;
}) {
  const { t } = useTranslation();
  // A CLI que só informa o tamanho não tem o que buscar: o contexto por turno fica no painel.
  const agents = useAgents().data;
  const informs = useAgentFeature()(task.agent, "context_breakdown");
  const unsupported = !!agents && !informs;
  const view = useContextView(task, !unsupported);
  const { state, turn, shares } = view;
  const offered = useCompactOffered(messages);
  const gap = unsupported ? "unsupported" : view.gap;
  const tone = CONTEXT_TONE[contextFill(task.context)?.level ?? "ok"];
  // "Outros 1 tipos" ocuparia a linha do próprio tipo.
  const top = shares.length === TOP + 1 ? shares : shares.slice(0, TOP);
  const others = shares.slice(top.length);
  const row = (key: string, color: string, label: ReactNode, value: string) => (
    <li key={key} className="flex items-center gap-2">
      <span aria-hidden className={cx("size-2 shrink-0", color)} />
      <span className="min-w-0 truncate">{label}</span>
      <span className="ms-auto tabular-nums">{value}</span>
    </li>
  );
  return (
    <>
      <ContextMeter task={task} rest={view.rest} onLeave={onLeave} />
      <section aria-labelledby="context-what" className="border-line flex flex-col gap-2 border-t pt-3 text-xs">
        <div className="flex items-baseline justify-between gap-2">
          <h3 id="context-what" className="text-xs font-semibold">{t("task.context.what")}</h3>
          <PlainButton className="shrink-0 underline-offset-2 hover:underline" onClick={onDetails}>{t("task.context.details")}</PlainButton>
        </div>
        {/* A mesma altura carregando, pronto e com erro: a caixa abre para cima e pularia debaixo do mouse. */}
        {gap ? <Gap task={task} gap={gap} /> : (
          <div data-state={state} className={cx("flex flex-col gap-2", offered ? "min-h-39" : "min-h-28")}>
            {state === "error" ? <Failed retry={view.refetch} /> : state === "loading" ? (
              <div role="status" className="flex flex-col gap-2">
                {["w-1/4", "w-1/3", "w-1/6", "w-2/5"].map((width) => (
                  <span key={width} aria-hidden className="flex h-4 items-center gap-2 motion-safe:animate-pulse">
                    <span className="bg-muted size-2" /><span className={cx("bg-muted h-2.5", width)} /><span className="bg-muted ms-auto h-2.5 w-1/6" />
                  </span>
                ))}
                <p className="text-muted-fg">{t("task.context.loadingShort")}</p>
              </div>
            ) : (
              <>
                <ul className="flex flex-col gap-2">
                  {top.map((share) => row(share.kind, share.kind === "messages" ? tone.bar : tone.rest, t(`usage.context.part.${share.kind}`), compact(share.tokens)))}
                  {others.length > 0 && row("others", tone.rest, t("task.context.others", { count: others.length }), compact(sum(others)))}
                </ul>
                <p className="text-muted-fg">{t("task.context.estimate", { agent: AGENT_LABEL[task.agent], turn: turn!.turn })}</p>
                {offered && <p className="text-muted-fg mt-1">{t("task.context.compactHint")}</p>}
              </>
            )}
          </div>
        )}
        <ContextActions task={task} compact={offered} onLeave={onLeave} />
      </section>
    </>
  );
}

function Failed({ retry }: { retry: () => unknown }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-2">
      <p role="alert" className="text-fg flex gap-2"><TriangleAlertIcon aria-hidden className="text-failed mt-0.5 size-3.5 shrink-0" />{t("task.context.whatError")}</p>
      <Button className="h-7 text-xs" onClick={() => void retry()}>{t("task.context.retry")}</Button>
    </div>
  );
}

/** Sem a composição: a frase de cada motivo. */
function Gap({ task, gap }: { task: Task; gap: NonNullable<View["gap"]> }) {
  const { t } = useTranslation();
  return (
    <p className="text-muted-fg flex gap-2">
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />{t(`task.context.gap.${gap}`, { agent: AGENT_LABEL[task.agent] })}
    </p>
  );
}

const COMPACT = "compact";

/** A CLI oferece o `/compact` nesta conversa. */
const useCompactOffered = (messages: ReadonlyArray<UIMessage>) =>
  useMemo(() => commandsOf(messages).some(({ name }) => name === COMPACT), [messages]);

/**
 * Compactar e Novo chat. Compactar manda o `/compact` da CLI, como se digitado: rodando, espera o turno acabar na fila. Abre um turno,
 * e por isso pergunta antes. `compact`: a CLI oferece o comando.
 */
function ContextActions({ task, compact: offered, onLeave }: { task: Task; compact: boolean; onLeave?: () => void }) {
  const { t } = useTranslation();
  const project = projectOf(task.origin_dir ?? task.cwd, useProjects().data ?? []);
  const send = useSendMessage();
  const running = !isIdle(task.status);
  const queued = (task.queue ?? []).length;
  const blocked = isSettled(task.status) && task.closed_at != null ? t("taskClose.notice")
    : task.worktree && task.worktree.state !== "active" ? t("task.composer.worktreeClosed")
    : !running && !canResume(task) ? t("task.composer.noSession")
    : task.queue?.some(({ text }) => text.trim() === `/${COMPACT}`) ? t("task.context.compactWaits")
    : undefined;
  const fill = contextFill(task.context);
  const button = "h-7 gap-1.5 px-2 text-xs";
  return (
    <div className="flex flex-wrap gap-2">
      {offered && (
        <Confirm
          trigger={<><ArchiveIcon aria-hidden className="size-3.5" /> {t("task.context.compact")}</>}
          triggerClassName={button}
          triggerVariant={fill && fill.level !== "ok" ? "solid" : undefined}
          triggerHint={blocked}
          disabled={!!blocked || send.isPending}
          title={t("task.context.compactTitle")}
          description={[t("task.context.compactWhat", { agent: AGENT_LABEL[task.agent] }), running && t(queued ? "task.context.compactAfterQueue" : "task.context.compactAfterTurn")]
            .filter(Boolean).join(" ")}
          confirm={t("task.context.compact")}
          onConfirm={() => {
            onLeave?.();
            // Pela promessa: o popover já fechou, e o `onError` de quem desmontou não é chamado.
            send.mutateAsync({ id: task.id, text: `/${COMPACT}`, ...(running && { queue: true }) })
              .catch((e: Error) => toast.error(t("task.context.compactError"), { description: e.message }));
          }}
        />
      )}
      <Button className={button} onClick={() => {
        onLeave?.();
        runAction("go.newChat", project && { kind: "project", project, cwd: project.path }, "button");
      }}>
        <MessageSquarePlusIcon aria-hidden className="size-3.5" /> {t("chat.new")}
      </Button>
    </div>
  );
}
