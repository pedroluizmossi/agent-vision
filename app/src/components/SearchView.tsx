import { useScope } from "@/lib/workspaces";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { DesktopBadge } from "./DesktopBadge";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import { Input } from "@ui-sdk/react/input";
import { SearchIcon } from "lucide-react";
import { conversationRoute } from "@/lib/chats";
import { useProjects, useSearch } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import { snippetParts } from "@/lib/search";
import { useSessionSearch } from "@/lib/sessions";
import { taskName } from "@/lib/task-name";
import { basename, relative, shortId } from "@/lib/format";
import { type Origin, originOf } from "@/lib/origin";
import type { Project } from "@/api";
import type { TFunction } from "i18next";
import type { SearchHit } from "@/bindings/core";
import { OriginSelect } from "./OriginSelect";
import { AgentChip, StatusBadge } from "./StatusBadge";

const KNOWN_KINDS = ["task", "user_message", "message", "result", "error", "tool_call"];

/** De quem é o trecho: a mensagem que não é do usuário diz quem pediu. */
function hitSource(t: TFunction, hit: SearchHit): string {
  if (hit.author) return hit.author;
  const origin = originOf(hit.origin);
  if (hit.kind === "user_message" && origin !== "user" && origin !== "unknown") return t(`origin.one.${origin}`);
  return t(`search.kind.${KNOWN_KINDS.includes(hit.kind) ? hit.kind : "other"}`);
}

export function SearchView({ q, origin }: { q: string; origin?: Origin }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [text, setText] = useState(q);
  // O que esta tela mesma pôs na URL: a resposta chega depois e não pode apagar o que se digitou no meio-tempo.
  const sent = useRef(q);
  useEffect(() => {
    if (q === sent.current) return;
    sent.current = q;
    setText(q);
  }, [q]);
  // Espera a digitação pausar antes de mudar a URL (e consultar o daemon).
  useEffect(() => {
    if (text === q) return;
    const timer = setTimeout(() => {
      sent.current = text.trim() ? text : "";
      void navigate({ to: "/search", search: { ...(text.trim() && { q: text }), origin }, replace: true });
    }, 250);
    return () => clearTimeout(timer);
  }, [text, q, origin, navigate]);
  const scope = useScope();
  const search = useSearch(q, scope.param, origin);
  const results = search.data ?? [];
  const now = Date.now();
  const { data: projects = [] } = useProjects();
  const sessionSearch = useSessionSearch(origin ? "" : q, scope.param);
  const sessionHits = (sessionSearch.data ?? []).filter(({ session }) => scope.includes(projectOf(session.cwd, projects)?.id));

  return (
    <section className="flex min-h-0 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <h1 className="text-xl font-semibold">{t("search.title")}</h1>
      <label className="border-line flex items-center gap-2 rounded-lg border px-3">
        <SearchIcon aria-hidden className="text-muted-fg size-4" />
        <Input
          type="search"
          autoFocus
          aria-label={t("search.input")}
          placeholder={t("search.placeholder")}
          value={text}
          onChange={(event) => setText(event.currentTarget.value)}
          className="min-w-0 flex-1 border-0 bg-transparent shadow-none"
        />
      </label>
      <OriginSelect value={origin} className="self-start" onChange={(next) => void navigate({ to: "/search", search: { ...(text.trim() && { q: text }), origin: next }, replace: true })} />
      {!q.trim() && <p className="text-muted-fg text-sm">{t("search.hint")}</p>}
      {search.isLoading && <p role="status" className="text-muted-fg text-sm">{t("search.searching")}</p>}
      {search.isError && <p role="alert" className="text-failed text-sm">{t("search.error")}</p>}
      {q.trim() && search.isSuccess && (
        <p role="status" className="text-muted-fg text-sm">{t("search.count", { count: results.length })}</p>
      )}
      <ul aria-label={t("search.results")} className="flex flex-col gap-2">
        {results.map(({ task, hits }) => (
          <li key={task.id}>
            <TaskMenu task={task}><Link
              to={conversationRoute(task)}
              params={{ taskId: task.id }}
              className="border-line hover:bg-muted flex flex-col gap-2 rounded-lg border px-4 py-3 text-sm no-underline"
            >
              <span className="flex flex-wrap items-center gap-2">
                <AgentChip agent={task.agent} />
                <span className="min-w-0 flex-1 truncate font-medium">{task.role ? `${task.role}: ` : ""}{taskName(task)}</span>
                <StatusBadge status={task.status} />
                {task.status === "failed" && task.failure && (
                  <span className="text-failed text-xs">{t(`failure.${task.failure}.title`)}</span>
                )}
                <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
                <span className="text-muted-fg text-xs">{relative(task.created_at, now)}</span>
              </span>
              {hits.map((hit) => (
                <span key={hit.seq} className="text-muted-fg flex gap-2 text-xs">
                  <span className="bg-muted shrink-0 rounded-sm px-1.5 py-px">
                    {hitSource(t, hit)}{hit.cited && ` · ${t("search.cited")}`}
                  </span>
                  <Snippet text={hit.snippet} />
                </span>
              ))}
            </Link></TaskMenu>
          </li>
        ))}
      </ul>
      {/* As sessões locais não dizem na busca quem pediu. */}
      {q.trim() && projects.length > 0 && origin && <p className="text-muted-fg text-xs">{t("search.sessions.noOrigin")}</p>}
      {q.trim() && projects.length > 0 && !origin && (
        <section aria-labelledby="search-sessions" className="flex flex-col gap-2">
          <h2 id="search-sessions" className="text-base font-semibold">{t("search.sessions.title")}</h2>
          <p className="text-muted-fg text-xs">{t("search.sessions.hint")}</p>
          {sessionSearch.isLoading && <p role="status" className="text-muted-fg text-sm">{t("search.searching")}</p>}
          {sessionSearch.isError && <p role="alert" className="text-failed text-sm">{t("search.sessions.error")}</p>}
          {sessionSearch.isSuccess && (
            <p role="status" className="text-muted-fg text-sm">{t("search.sessions.count", { count: sessionHits.length })}</p>
          )}
          <ul aria-label={t("search.sessions.results")} className="flex flex-col gap-2">
            {sessionHits.map(({ session, snippets }) => (
              <li key={`${session.agent}:${session.id}`}>
                <SessionMenu session={session}><Link
                  to="/sessions/$agent/$sessionId"
                  params={{ agent: session.agent, sessionId: session.id }}
                  className="border-line hover:bg-muted flex flex-col gap-2 rounded-lg border px-4 py-3 text-sm no-underline"
                >
                  <span className="flex flex-wrap items-center gap-2">
                    {session.desktop ? <DesktopBadge desktop={session.desktop} /> : <AgentChip agent={session.agent} />}
                    <span className="min-w-0 flex-1 truncate font-medium">{/* Título vazio (`""`) também é sem título. */}
                    {session.title || t("search.sessions.untitled")}</span>
                    {session.cwd && <span className="text-muted-fg truncate text-xs">{projectName(projects, session.cwd)}</span>}
                    <span className="text-muted-fg text-xs">{relative(new Date(session.updated_at_ms).toISOString(), now)}</span>
                  </span>
                  {snippets.map((snippet, i) => (
                    <span key={i} className="text-muted-fg flex text-xs">
                      <Snippet text={snippet} />
                    </span>
                  ))}
                </Link></SessionMenu>
              </li>
            ))}
          </ul>
        </section>
      )}
    </section>
  );
}

function Snippet({ text }: { text: string }) {
  return (
    <span className="min-w-0 break-words">
      {snippetParts(text).map((part, i) =>
        part.match ? <mark key={i} className="bg-primary/20 text-fg rounded-sm">{part.text}</mark> : <span key={i}>{part.text}</span>,
      )}
    </span>
  );
}

/** Nome do projeto cadastrado mais específico que contém a pasta da sessão. */
function projectName(projects: Project[], cwd: string): string {
  return projectOf(cwd, projects)?.name ?? basename(cwd);
}
