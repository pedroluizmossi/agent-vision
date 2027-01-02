// O que um aviso diz e aonde ele leva. Só dado e regras puras: quem decide se avisa é `lib/notify.ts`, quem desenha é
// `components/NoticeCard.tsx` e quem abre a tela é `lib/notice-open.ts`.
import i18next from "i18next";
import type { QueryClient } from "@tanstack/react-query";
import type { AssistantAction, Bot, Preset, Project, Task, TaskStatus, WorkItemChange } from "@/api";
import { taskFace } from "@/lib/agent-faces";
import { panelsAsText } from "@/lib/agent-panel-text";
import { isAssistantConversation } from "@/lib/assistant";
import { questionsForUser, type UserQuestion } from "@/lib/asked-question";
import { conversationRoute } from "@/lib/chats";
import { keys } from "@/lib/daemon/cache";
import { projectOf } from "@/lib/projects";
import { hideSecrets } from "@/lib/secrets";
import { taskName } from "@/lib/task-name";
import { plainText } from "@/lib/work-item-list";

/** A tela de um aviso. Só dado: no app desktop ela vai com a notificação do sistema e volta com o clique. */
export type NoticeTarget =
  /** `question`: a pergunta que o campo responde; `null` é a do fim do turno. */
  | { kind: "conversation"; id: string; route: ReturnType<typeof conversationRoute>; question?: number | null }
  | { kind: "run"; id: string }
  /** A conversa de uma tarefa de outra máquina. */
  | { kind: "remote"; machine: string; id: string }
  | { kind: "activity" }
  | { kind: "work-item"; change: Pick<WorkItemChange, "provider" | "id" | "url" | "projects"> }
  | { kind: "work-items" }
  /** A tabela de todas as tarefas, com as das outras máquinas. */
  | { kind: "tasks" }
  | { kind: "home" };

/** O que o aviso espera do usuário. Sem isto, ele só informa. */
export type NoticeAsk =
  /** As perguntas já avisadas, da mais antiga para a mais nova. */
  | { kind: "questions"; numbers: (number | null)[] }
  /** O agent parou no meio do turno. */
  | { kind: "permission" }
  | { kind: "request"; action: AssistantAction }
  /** Uma tarefa de outra máquina parou à espera do usuário; a resposta se dá na conversa. */
  | { kind: "remote"; id: string }
  | { kind: "run"; id: string };

export interface Notice {
  /** Um por conversa: o aviso novo dela troca o que já está na tela. */
  id: string;
  title: string;
  /** Ao lado do nome: o projeto ou o número da pergunta. */
  aside?: string;
  text: string;
  /** O estado, para a cor e a forma da marca. */
  status?: TaskStatus;
  /** Dona do rosto e das respostas. */
  task?: Task;
  ask?: NoticeAsk;
  open?: NoticeTarget;
  /** O que aconteceu depois, com a pergunta ainda à espera. */
  note?: string;
  /** Um fim entre vários: os que chegam quase juntos viram um aviso só. */
  ending?: boolean;
  /** O aviso que junta os outros: o título de cada um. */
  bundled?: Record<string, string>;
  at: number;
}

export const isNotice = (data: unknown): data is Notice => !!data && typeof data === "object" && "id" in data && "text" in data && "at" in data;

const NAME_MAX = 60;
const TEXT_MAX = 220;

function clip(text: string, max: number): string {
  if (text.length <= max) return text;
  const cut = text.slice(0, max - 1);
  const space = cut.lastIndexOf(" ");
  return `${(space > max / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
}

const FENCE = /^[ \t]*(`{3,}|~{3,})[^\n]*\n[\s\S]*?(?:\n[ \t]*\1[ \t]*(?=\n|$)|$(?![\s\S]))/gm;

/** Tira os comentários HTML numa passada só: o que a retirada de um recompõe também sai, e o que não fecha vai até o fim. */
function withoutComments(text: string): string {
  if (!text.includes("<!--")) return text;
  const kept: string[] = [];
  let at = 0;
  while (at < text.length) {
    kept.push(text[at++]);
    if (kept.at(-1) !== "-" || kept.slice(-4).join("") !== "<!--") continue;
    kept.length -= 4;
    // `<!-->` já é um comentário inteiro: os traços da abertura servem ao fim.
    const end = text.indexOf("-->", at - 2);
    at = end < 0 ? text.length : end + 3;
  }
  return kept.join("");
}

/** O começo de um texto do agent em texto puro: sem Markdown, título, código, tabela, painel nem segredo. */
export function noticeSnippet(markdown: string, max = TEXT_MAX): string {
  // De novo no fim: tirar o Markdown pode juntar as partes de um comentário.
  const plain = (text: string) => withoutComments(plainText(withoutComments(text)
    .replace(/^[ \t]*(?:\|.*|(?:[-*_][ \t]*){3,})$/gm, "")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/~~/g, "")
    .replace(/(^|[\s(])([*_])(?=\S)([^*_\n]*\S)\2(?=[\s).,;:!?]|$)/gm, "$1$3"))).replace(/ {2,}/g, " ").trim();
  const safe = hideSecrets(markdown);
  const prose = safe.replace(FENCE, "");
  // O título de uma seção sozinho ("Pronto") grudaria na frase seguinte.
  return clip(plain(prose.replace(/^ {0,3}#{1,6}\s.*$/gm, "")) || plain(prose) || plain(panelsAsText(safe).replace(FENCE, "")), max);
}

/** O nome que o usuário conhece: o Assistente, o bot, o preset ou o título da conversa. A CLI não fala por ninguém. */
export function speaker(qc: QueryClient, task: Task): string {
  if (isAssistantConversation(task)) return i18next.t("help.title");
  const face = taskFace(task, qc.getQueryData<Preset[]>(keys.presets), qc.getQueryData<Bot[]>(keys.bots));
  return face.kind === "cli" ? conversationName(task) : face.name;
}

export const conversationName = (task: Task) => noticeSnippet(taskName(task), NAME_MAX) || task.role || i18next.t("notify.conversation");

export const projectName = (qc: QueryClient, task: Task): string | undefined =>
  projectOf(task.origin_dir ?? task.cwd, qc.getQueryData<Project[]>(keys.projects) ?? [])?.name;

export const conversationTarget = (task: Task, question?: number | null): NoticeTarget =>
  ({ kind: "conversation", id: task.id, route: conversationRoute(task), ...(question === undefined ? {} : { question }) });

/** O que contar de um fim: a causa da falha ou o começo da resposta; o pedido, só sem nada melhor. */
export function endingText(task: Task): string {
  if (task.status === "failed" && task.failure) {
    return `${i18next.t(`failure.${task.failure}.title`)} ${i18next.t(`failure.${task.failure}.hint`)}`;
  }
  return noticeSnippet(task.summary ?? "") || noticeSnippet(task.prompt);
}

/** A pergunta que o aviso mostra: a mais nova das avisadas que ainda espera, ou a que o usuário já está respondendo (`answering`). */
export function askedNow(task: Task, numbers: readonly (number | null)[], answering?: number | null): { question: UserQuestion; others: number } | null {
  const open = questionsForUser(task).filter((q) => numbers.includes(q.number));
  const question = open.find((q) => q.number === answering) ?? open.at(-1);
  return question ? { question, others: open.length - 1 } : null;
}

export const questionAside = (number: number | null) => (number == null ? undefined : i18next.t("notify.questionNumber", { number }));
