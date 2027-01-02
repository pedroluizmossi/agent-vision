import { useEffect, useMemo, useState } from "react";
import { isIdle, type Attachment, type Autonomy, type Task, type TaskEvent } from "@/api";
import type { MessageAuthor, MessagePart } from "@/bindings/core";
import { agentStartup } from "./agent-startup";
import { useAnswerQuestion, useSendMessage, useTaskPartialMode } from "@/lib/daemon";
import { isCommand } from "@/lib/slash-commands";
import { lastScreen, type PartOf, returnable } from "@/lib/message";
import { useUserSettings } from "@/lib/settings-context";
import { createTranscript, messageText, metadataOf, updateTranscript, userHistory, type TranscriptMessage } from "@/lib/transcript";

/** Opções de um envio imediato: valem do turno em diante. */
export interface TurnOptions {
  autonomy?: Autonomy;
  /** `""` volta ao padrão da CLI. */
  model?: string;
  /** `""` volta ao padrão do modelo. */
  effort?: string;
}

/** Nada escolhido para o próximo envio. */
export const NO_OPTIONS: TurnOptions = {};

/** O esforço que a próxima mensagem encontra: o da última da fila que o muda, ou o da tarefa. */
export function queuedEffort(task: Pick<Task, "effort" | "queue">): string | null {
  const queued = task.queue?.findLast((item) => item.effort !== undefined)?.effort;
  return queued === undefined ? task.effort : queued || null;
}

/** Só o que mudou em relação à tarefa vai no envio. */
export function changedOptions(task: Pick<Task, "autonomy" | "model" | "effort">, options: TurnOptions): TurnOptions {
  const out: TurnOptions = {};
  if (options.autonomy && options.autonomy !== task.autonomy) out.autonomy = options.autonomy;
  if (options.model !== undefined && options.model !== (task.model ?? "")) out.model = options.model;
  if (options.effort !== undefined && options.effort !== (task.effort ?? "")) out.effort = options.effort;
  return out;
}

/**
 * Níveis de esforço que o modelo aceita: os do modelo escolhido, os do padrão quando nenhum foi
 * escolhido, ou todos os do catálogo para um id que o catálogo não conhece. Um esforço atual que a
 * lista não tem (preset antigo) continua escolhível.
 */
export function effortChoices(
  catalog: ReadonlyArray<{ id: string; default: boolean; efforts: string[] }>,
  model: string,
  current: string,
): string[] {
  const target = model ? catalog.find((m) => m.id === model) : catalog.find((m) => m.default);
  const efforts = target ? target.efforts : model ? [...new Set(catalog.flatMap((m) => m.efforts))] : [];
  return current && !efforts.includes(current) ? [...efforts, current] : efforts;
}

/** O id sem o esforço de uma variante (`gemini-4-neon-high`). O `-max` fica: em outras CLIs ele nomeia outro modelo. */
const family = (id: string) => id.replace(/-(low|medium|high|xhigh)$/, "");

const slug = (text: string) =>
  text.toLowerCase().replace(/\[.*\]$/, "").replace(/^.*\//, "").replace(/[^a-z0-9]+/g, "-").replace(/-\d{8}$/, "").replace(/^-|-$/g, "");

/**
 * Se quem respondeu é o modelo escolhido (`null`: o padrão da CLI). O escolhido pode ser um apelido
 * ("sonnet") e a resposta vir com o id completo: quem os liga é o nome no catálogo ("Sonnet 5.5").
 */
export function answeredAsChosen(
  catalog: ReadonlyArray<{ id: string; name: string; default: boolean }>,
  chosen: string | null,
  used: string,
): boolean {
  const target = chosen ? catalog.find((m) => m.id === chosen) : catalog.find((m) => m.default);
  const id = chosen || target?.id;
  if (!id) return false;
  const answer = slug(used);
  if (answer === slug(id) || family(answer) === family(slug(id))) return true;
  if (target) return answer.endsWith(`-${slug(target.name)}`) || answer === slug(target.name);
  // Sem catálogo, só um apelido sem versão pode casar com uma parte do id.
  return !/\d/.test(id) && answer.split("-").includes(slug(id));
}

/** O último pedido do usuário, para repeti-lo depois de um turno que não concluiu. */
export interface LastRequest {
  text: string;
  parts: MessagePart[];
  attachments: Attachment[];
  /** O pedido no log, de onde o daemon o copia inteiro. Ausente nas tarefas antigas, que não gravaram o primeiro. */
  resend?: Resend;
}

/**
 * A mensagem do assistente ou de um bot que a conversa acabou de tirar ao voltar até ela, com o texto dela no campo: mandada
 * sem edição, ela continua de quem a escreveu.
 */
export function rewoundMessage(events: readonly TaskEvent[] | undefined): { text: string; parts: MessagePart[]; resend: Resend } | null {
  const back = events?.findLast((event) => event.type === "rewound" || event.type === "user_message");
  if (back?.type !== "rewound") return null;
  const said = events!.find((event) => event.seq === back.to);
  return said?.type === "user_message" && said.author ? { text: said.text, parts: returnable(said.parts), resend: { seq: said.seq, author: said.author } } : null;
}

/** A mensagem que o daemon repete: texto, partes e quem a escreveu saem do log. */
export interface Resend {
  seq: number;
  author?: MessageAuthor;
}

/** O que acompanha o texto de um envio. */
export interface SendExtra {
  parts?: MessagePart[];
  /** O número da pergunta registrada que esta mensagem responde. */
  question?: number;
  resend?: Resend;
  /**
   * A tela em que o usuário está. Não vai com um comando, com a resposta a uma pergunta nem numa repetida, e a mesma tela não se
   * repete a cada mensagem: só vai de novo quando muda, ou quando saiu da conversa com uma volta.
   */
  screen?: PartOf<"screen"> | null;
}

/**
 * A conversa de uma tarefa. O transcript vem dos eventos no cache (montado aos poucos: só a última
 * mensagem muda a cada evento), e o LiveTranscript acrescenta a resposta parcial. Enviar com a
 * tarefa rodando põe a mensagem na fila do daemon, de onde ela entra no turno (`messageDuringTurn`); parada, manda na hora com as opções do turno.
 */
export function useTaskChat(task: Task, events: TaskEvent[]) {
  const running = !isIdle(task.status);
  // Um montador por tarefa; ele recomeça sozinho se a lista de eventos não continuar a anterior.
  const transcript = useMemo(() => createTranscript(), [task.id]);
  const base = useMemo(
    () => updateTranscript(transcript, task, events),
    // Só o pedido e a data entram no transcript (tarefas antigas sem `user_message`), não a tarefa toda.
    [transcript, task.prompt, task.created_at, events],
  );
  const partialMode = useTaskPartialMode(task.id);
  const history = useMemo(() => userHistory(base), [base]);
  const lastRequest = useMemo(() => lastUserRequest(base), [base]);
  const send = useSendMessage();
  const answer = useAnswerQuestion();
  const { messageDuringTurn } = useUserSettings();
  // Envio otimista: exibe a bolha do usuário e o estado rodando na hora, até o `user_message` real chegar do daemon.
  const [optimistic, setOptimistic] = useState<{
    taskId: string;
    eventsAtSend: number;
    message: TranscriptMessage;
  } | null>(null);

  useEffect(() => {
    if (optimistic && (optimistic.taskId !== task.id || events.length > optimistic.eventsAtSend)) {
      setOptimistic(null);
    }
  }, [optimistic, task.id, events.length]);

  const activeOptimistic = optimistic && optimistic.taskId === task.id && events.length <= optimistic.eventsAtSend
    ? optimistic.message
    : null;

  const visibleMessages = useMemo(
    () => (activeOptimistic ? [...base, activeOptimistic] : base),
    [base, activeOptimistic],
  );

  return {
    messages: visibleMessages,
    /** O último evento que já está em `messages`. */
    seq: events.at(-1)?.seq ?? 0,
    partialMode,
    startup: agentStartup(task, events, !!partialMode),
    /** Verdadeiro enquanto o envio otimista ainda aguarda o evento `user_message` voltar pelo WebSocket. */
    optimisticRunning: activeOptimistic !== null,
    /** Pedidos do usuário, do mais novo ao mais velho (o ↑ do campo). */
    history,
    lastRequest,
    sending: send.isPending || answer.isPending,
    send: async (text: string, attachments: Attachment[] = [], options: TurnOptions = {}, { parts: own = [], question, resend, screen }: SendExtra = {}) => {
      // A pergunta que o campo responde é a de agora, não a de uma resposta que voltou a ele.
      const parts = question == null ? [...own] : own.filter((part) => part.type !== "answer");
      const bare = question != null || !!resend || text.trimStart().startsWith("/") || parts.some((part) => part.type === "screen");
      if (screen && !bare && lastScreen([...base.filter((m) => m.role === "user"), ...(task.queue ?? [])])?.line !== screen.line) parts.push(screen);
      const asked = question == null ? undefined : task.questions?.find((q) => q.number === question);
      const shown: MessagePart[] = asked ? [{ type: "answer", number: asked.number, question: asked.text }, ...parts] : parts;
      if (!running) {
        setOptimistic({
          taskId: task.id,
          eventsAtSend: events.length,
          message: {
            id: `optimistic-${Date.now()}`,
            role: "user",
            parts: [{ type: "text", content: text }],
            metadata: {
              at: new Date().toISOString(),
              ...(attachments.length ? { attachments } : {}),
              ...(shown.length ? { sent: shown } : {}),
              ...(resend?.author ? { author: resend.author } : { origin: "user" }),
            },
          } as TranscriptMessage,
        });
      }
      try {
        const message = {
          id: task.id,
          text,
          ...(attachments.length ? { attachments: attachments.map((a) => a.name) } : {}),
          ...(resend ? { resend: resend.seq } : parts.length ? { parts } : {}),
          // Na fila só o esforço vai com a mensagem.
          ...(running ? (options.effort === undefined ? {} : { effort: options.effort }) : options),
          // Um comando da CLI só vale como mensagem própria: no meio do turno ele seria só texto.
          ...(running && messageDuringTurn === "enter" && !isCommand(text) ? { enter_turn: true } : {}),
        };
        if (question != null) return await answer.mutateAsync({ ...message, number: question });
        return await send.mutateAsync({ ...message, ...(running ? { queue: true } : {}) });
      } catch (err) {
        setOptimistic(null);
        throw err;
      }
    },
  };
}

function lastUserRequest(messages: ReadonlyArray<TranscriptMessage>): LastRequest | null {
  const last = messages.findLast((m) => m.role === "user");
  if (!last) return null;
  const meta = metadataOf(last);
  // O id é `u-<seq>`.
  const seq = Number(last.id.slice(2));
  return {
    text: messageText(last),
    parts: returnable(meta?.sent),
    attachments: meta?.attachments ?? [],
    ...(seq > 0 && { resend: { seq, ...(meta?.author && { author: meta.author }) } }),
  };
}
