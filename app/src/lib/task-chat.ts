import { useEffect, useMemo, useState } from "react";
import { isIdle, type Attachment, type Autonomy, type Task, type TaskEvent } from "@/api";
import type { MessageAuthor } from "@/bindings/core";
import { agentStartup } from "./agent-startup";
import { useAnswerQuestion, useSendMessage, useTaskPartialMode } from "@/lib/daemon";
import { isCommand } from "@/lib/slash-commands";
import { splitCommandResults } from "@/lib/command-results";
import { splitScreen, withScreen } from "@/lib/screen-line";
import { useUserSettings } from "@/lib/settings-context";
import { useHeldScreen } from "@/lib/task-workspace";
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
  attachments: Attachment[];
  /** De quem é e o `seq` dele, se não foi o usuário que o escreveu: repetido, ele continua sendo de quem era. */
  resend?: Resend;
}

/**
 * A mensagem do assistente ou de um bot que a conversa acabou de tirar ao voltar até ela, com o texto dela no campo: mandada
 * sem edição, ela continua de quem a escreveu.
 */
export function rewoundMessage(events: readonly TaskEvent[] | undefined): { text: string; resend: Resend } | null {
  const back = events?.findLast((event) => event.type === "rewound" || event.type === "user_message");
  if (back?.type !== "rewound") return null;
  const said = events!.find((event) => event.seq === back.to);
  return said?.type === "user_message" && said.author ? { text: said.text, resend: { seq: said.seq, author: said.author } } : null;
}

export interface Resend {
  seq: number;
  author: MessageAuthor;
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
  const held = useHeldScreen(task);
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
    /**
     * `question`: o número da pergunta registrada que esta mensagem responde. `decorate` junta ao texto o que acompanha a mensagem
     * (a tela atual), menos num comando, na resposta a uma pergunta, numa repetida de outro autor e na que já leva a tela em que foi escrita.
     */
    send: async (written: string, attachments: Attachment[] = [], options: TurnOptions = {}, question?: number, resend?: Resend, decorate?: (text: string) => string) => {
      const bare = question != null || !!resend || written.trimStart().startsWith("/") || !!splitScreen(splitCommandResults(written).text).screen;
      const line = bare ? null : held.take(written);
      const text = line ? withScreen(written, line) : bare || !decorate ? written : decorate(written);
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
              ...(resend && { author: resend.author }),
            },
          } as TranscriptMessage,
        });
      }
      try {
        const message = {
          id: task.id,
          text,
          ...(attachments.length ? { attachments: attachments.map((a) => a.name) } : {}),
          ...(resend && { resend: resend.seq }),
          // Na fila só o esforço vai com a mensagem.
          ...(running ? (options.effort === undefined ? {} : { effort: options.effort }) : options),
          // Um comando da CLI só vale como mensagem própria: no meio do turno ele seria só texto.
          ...(running && messageDuringTurn === "enter" && !isCommand(text) ? { enter_turn: true } : {}),
        };
        if (question != null) return await answer.mutateAsync({ ...message, number: question });
        return await send.mutateAsync({ ...message, ...(running ? { queue: true } : {}) });
      } catch (err) {
        setOptimistic(null);
        if (line) held.keep(line, written);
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
    attachments: meta?.attachments ?? [],
    ...(meta?.author && Number.isInteger(seq) && { resend: { seq, author: meta.author } }),
  };
}
