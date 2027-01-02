// O que foi com a mensagem além do texto: uma linha por parte embaixo do balão, fechada até o clique, com as mesmas ações em todas.

import { createContext, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  CircleDotIcon, CircleHelpIcon, CopyIcon, ExternalLinkIcon, FileIcon, FileTextIcon, GitBranchIcon, GitPullRequestIcon, ListTodoIcon, MessagesSquareIcon,
  NetworkIcon, PuzzleIcon, QuoteIcon, RefreshCwIcon, SquareTerminalIcon, type LucideIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { api } from "@/api";
import type { ContextRef, MessagePart, MessageReference, PartField } from "@/bindings/core";
import { CommandDetails, CommandStatusText } from "@/components/CommandResults";
import { Markdown } from "@/components/Content";
import { Disclosure } from "@/components/Disclosure";
import { copyText } from "@/components/menus/ActionMenu";
import { WorkItemMarkdown } from "@/components/WorkItemMarkdown";
import { conversationRoute } from "@/lib/chats";
import { contextKey } from "@/lib/context/registry";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { count } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { citable, messageLang, partName } from "@/lib/message";
import { openCenterFile, useWorkspaceStore } from "@/lib/task-workspace";
import { validateRootSearch } from "@/router-search";

interface Scope {
  projectId?: string;
  taskId?: string;
  /** Põe a parte no campo desta conversa e devolve se ela coube. */
  cite?: (part: MessagePart) => boolean;
  openFile: (projectId: string, path: string) => void;
}

const PartScopeContext = createContext<Scope | null>(null);

/** De onde são as mensagens de dentro: o projeto, para ler de novo o que foi citado, e o campo que recebe uma parte. */
export function PartScope({ projectId, taskId, cite, children }: { projectId?: string; taskId?: string; cite?: (part: MessagePart) => boolean; children: ReactNode }) {
  const store = useWorkspaceStore();
  // As mensagens não se refazem quando o campo muda.
  const latest = useRef(cite);
  latest.current = cite;
  const canCite = !!cite;
  const value = useMemo<Scope>(() => ({
    projectId, taskId,
    ...(canCite && { cite: (part) => latest.current?.(part) ?? false }),
    openFile: (project, path) => openCenterFile(store, project, path, "view"),
  }), [projectId, taskId, canCite, store]);
  return <PartScopeContext value={value}>{children}</PartScopeContext>;
}

const REFERENCE_ICON: Record<MessageReference["kind"], LucideIcon> = {
  item: CircleDotIcon, pull: GitPullRequestIcon, task: ListTodoIcon, chat: MessagesSquareIcon, git: GitBranchIcon, file: FileIcon, plugin: PuzzleIcon, other: FileTextIcon,
};
const PART_ICON: Partial<Record<MessagePart["type"], LucideIcon>> = {
  commands: SquareTerminalIcon, plan: NetworkIcon, conversation: MessagesSquareIcon, answer: QuoteIcon, plugin: PuzzleIcon, unknown: CircleHelpIcon,
};

export const partIcon = (part: MessagePart): LucideIcon =>
  (part.type === "reference" ? REFERENCE_ICON[part.kind] : PART_ICON[part.type]) ?? FileTextIcon;

/** O nome da parte no cartão e no chip. */
export function usePartTitle() {
  const { t } = useTranslation();
  return (part: MessagePart): string => {
    switch (part.type) {
      case "screen": return t("transcript.screen.at", { name: part.label || t(`transcript.screen.${part.kind}`) });
      case "answer": return t("question.answering", { number: part.number });
      default: return partName(part);
    }
  };
}

function Fields({ fields }: { fields?: PartField[] }) {
  if (!fields?.length) return null;
  return (
    <dl className="grid grid-cols-[minmax(0,max-content)_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs wrap-anywhere">
      {fields.map((field, i) => <div key={i} className="contents"><dt className="text-muted-fg">{field.label}</dt><dd>{field.value}</dd></div>)}
    </dl>
  );
}

const Plain = ({ text }: { text: string }) => <pre className="text-xs whitespace-pre-wrap wrap-anywhere">{text}</pre>;

/** O texto de uma issue ou de um PR: o cabeçalho que o agent lê e, depois da linha em branco, o Markdown de quem escreveu. */
function ItemText({ text }: { text: string }) {
  const blank = text.indexOf("\n\n");
  const head = blank < 0 ? text : text.slice(0, blank);
  const body = blank < 0 ? "" : text.slice(blank).trim();
  return (
    <>
      <p className="text-muted-fg text-xs whitespace-pre-wrap wrap-anywhere">{head}</p>
      {body && <WorkItemMarkdown text={body} />}
    </>
  );
}

/** O conteúdo da parte, no cartão e na prévia do chip. */
export function PartBody({ part }: { part: MessagePart }) {
  const { t } = useTranslation();
  switch (part.type) {
    case "reference":
      return (
        <>
          {part.shortened != null && <p className="text-muted-fg text-xs">{t("part.shortenedHint", { total: count(part.shortened) })}</p>}
          <Fields fields={part.fields} />
          {part.kind === "item" || part.kind === "pull" ? <ItemText text={part.text} /> : <Plain text={part.text} />}
        </>
      );
    case "plugin": return <><Fields fields={part.fields} /><Plain text={part.text} /></>;
    case "commands": return part.results.map((result, i) => <CommandDetails key={i} result={result} />);
    case "conversation": return <Markdown text={part.text} className="text-sm" />;
    case "plan":
    case "context": return <Plain text={part.text} />;
    case "screen": return <Plain text={part.line} />;
    case "answer": return <p className="text-sm wrap-anywhere">{part.question}</p>;
    default: return null;
  }
}

function partText(part: MessagePart): string {
  if (part.type === "commands") return part.results.map((result) => [`$ ${result.command.trim()}`, result.output].filter(Boolean).join("\n")).join("\n\n");
  return "text" in part ? part.text : "";
}

const ACTION = "h-7 gap-1.5 px-2 text-xs";

/** Abre a conversa que a parte cita, se ela ainda existe. */
function OpenTask({ id }: { id: string }) {
  const { t } = useTranslation();
  const task = useTask(id).data;
  return task ? (
    <Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => validateRootSearch(s)} className="inline-flex h-7 items-center gap-1.5 px-2 text-xs">
      <ExternalLinkIcon aria-hidden className="size-3.5" />{t("part.open")}
    </Link>
  ) : null;
}

function OpenPart({ url, target, scope }: { url?: string; target?: ContextRef; scope: Scope | null }) {
  const { t } = useTranslation();
  if (url) return <Button className={ACTION} onClick={() => void openExternal(url)}><ExternalLinkIcon aria-hidden className="size-3.5" />{t("context.openItem")}</Button>;
  if (target?.kind === "task") return <OpenTask id={target.id} />;
  if (target?.kind === "project_file" && scope) {
    return <Button className={ACTION} onClick={() => scope.openFile(target.projectId, target.path)}><FileIcon aria-hidden className="size-3.5" />{t("part.open")}</Button>;
  }
  return null;
}

/** O que a referência diz agora, lido na hora, sem mexer no que foi enviado. */
function NowText({ reference, target, projectId, taskId }: { reference: MessageReference; target: ContextRef; projectId: string; taskId?: string }) {
  const { t } = useTranslation();
  const now = useQuery({
    queryKey: ["context-now", projectId, taskId, contextKey(target)],
    queryFn: () => api.resolveContext(projectId, [target], { taskId, lang: messageLang() }),
    retry: false, gcTime: 0, staleTime: 0,
  });
  const item = now.data?.items[0];
  if (now.isFetching) return <p role="status" className="text-muted-fg text-xs">{t("context.loading")}</p>;
  if (now.isError || !item) return <p role="alert" className="text-failed text-xs">{t("part.nowError")}</p>;
  if (item.text === reference.text) return <p role="status" className="text-muted-fg text-xs">{t("part.same")}</p>;
  return (
    <section aria-label={t("part.now")} className="border-line flex min-w-0 flex-col gap-2 border-t pt-2">
      <p role="status" className="text-xs font-medium">{t("part.changed")}</p>
      <PartBody part={{ type: "reference", ...item }} />
      <p className="border-line border-t pt-2 text-xs font-medium">{t("part.before")}</p>
    </section>
  );
}

function PartActions({ part }: { part: MessagePart }) {
  const { t } = useTranslation();
  const scope = useContext(PartScopeContext);
  const [now, setNow] = useState(false);
  const reference = part.type === "reference" ? part : undefined;
  const target = reference?.target;
  const projectId = target?.kind === "project_file" ? target.projectId : scope?.projectId;
  const again = scope?.cite ? citable(part) : null;
  return (
    <>
      <div className="flex flex-wrap items-center gap-1">
        <Button className={ACTION} onClick={() => void copyText(partText(part))}><CopyIcon aria-hidden className="size-3.5" />{t("part.copy")}</Button>
        <OpenPart url={"url" in part ? part.url : undefined} target={target} scope={scope} />
        {again && (
          <Button className={ACTION} onClick={() => { if (scope!.cite!(again)) toast.success(t("part.cited")); else toast.error(t("part.citeFull")); }}>
            <QuoteIcon aria-hidden className="size-3.5" />{t("part.cite")}
          </Button>
        )}
        {reference && target && projectId && (
          <Button className={ACTION} aria-expanded={now} onClick={() => setNow(!now)}><RefreshCwIcon aria-hidden className="size-3.5" />{t("part.now")}</Button>
        )}
      </div>
      {now && reference && target && projectId && <NowText reference={reference} target={target} projectId={projectId} taskId={scope?.taskId} />}
    </>
  );
}

export function PartCard({ part }: { part: MessagePart }) {
  const { t } = useTranslation();
  const title = usePartTitle()(part);
  const Icon = partIcon(part);
  // Não há o que abrir: o conteúdo ficou com a versão que o gravou.
  if (part.type === "unknown") {
    return <p className="text-muted-fg flex items-center gap-2 px-3 py-1.5 text-xs"><Icon aria-hidden className="size-3.5 shrink-0" /><span className="min-w-0 truncate">{title}</span></p>;
  }
  const command = part.type === "commands" ? part.results[0] : undefined;
  return (
    <Disclosure className="border-line max-w-full rounded-lg border text-sm" triggerClassName="px-3 py-1.5 font-normal [&>svg]:text-muted-fg" summary={<>
        <Icon aria-hidden className="size-3.5 shrink-0" />
        <span className={cx("min-w-0 truncate text-xs", command && "font-mono")}>{command ? title.split("\n")[0] : title}</span>
        {command && <CommandStatusText result={command} />}
        {part.type === "plugin" && part.name && <span className="text-muted-fg max-w-32 shrink-0 truncate text-xs">{part.name}</span>}
        {part.type === "reference" && part.shortened != null && <span className="text-muted-fg shrink-0 text-xs">{t("part.shortened")}</span>}
      </>}>
      <div className="border-line flex max-h-96 min-w-0 flex-col gap-2 overflow-auto border-t px-3 py-2">
        <PartActions part={part} />
        <PartBody part={part} />
      </div>
    </Disclosure>
  );
}

/** Os cartões de uma mensagem. `className`: a largura e o lado do balão a que pertencem. */
export function PartCards({ cards, className = "w-full max-w-[85%] items-end" }: { cards: MessagePart[]; className?: string }) {
  const { t } = useTranslation();
  if (cards.length === 0) return null;
  return (
    <ul aria-label={t("part.sent")} className={cx("flex flex-col gap-1", className)}>
      {cards.map((part, i) => <li key={i} className="max-w-full min-w-0"><PartCard part={part} /></li>)}
    </ul>
  );
}
