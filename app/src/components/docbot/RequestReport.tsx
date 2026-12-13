import { useTranslation } from "react-i18next";
import {
  AlertTriangleIcon,
  CheckIcon,
  CircleSlashIcon,
  ExternalLinkIcon,
  RefreshCwIcon,
  RocketIcon,
  ScanSearchIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Analysis, BotEvent, Citation, Gap, RequestDetail, TargetCoverage } from "@/api";
import { CoverageBadge, RequestStateBadge, VerdictBadge } from "@/components/docbot/DocbotBadges";
import { GapCard } from "@/components/docbot/GapCard";
import { JobStatusLine } from "@/components/JobStatusLine";
import { cx } from "@/lib/cx";
import {
  useAnalyzeBotRequest,
  useBotEvents,
  useBotRequest,
  useMarkBotRequestReleased,
  useProjects,
  useRefreshBotRequest,
} from "@/lib/daemon";
import {
  ANALYSIS_JOB,
  canMarkReleased,
  citationLabel,
  currentAnalysis,
  isPendingGap,
  projectName,
  pullLabel,
  pullUrl,
  shortSha,
  showsEventText,
} from "@/lib/docbot";
import { dateTime, money, relative } from "@/lib/format";
import { useLatestJob } from "@/lib/jobs";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { defineControl } from "@/lib/control-actions";

const reanalyzeAction = defineControl("requestReport.reanalyze", "docbot.report.reanalyze");
const refreshAction = defineControl("requestReport.refresh", "docbot.report.refresh");
const markReleasedAction = defineControl("requestReport.markReleased", "docbot.markReleased");


/** O parecer de um pedido: a análise em vigor, as lacunas com as ações, o que ficou de fora e o histórico. */
export function RequestReport({ requestId }: { requestId: string }) {
  const { t } = useTranslation();
  const detail = useBotRequest(requestId);
  if (detail.isError) return <p role="alert" className="text-failed text-sm">{detail.error.message}</p>;
  if (!detail.data) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>;
  return <Report detail={detail.data} />;
}

function Report({ detail }: { detail: RequestDetail }) {
  const { t } = useTranslation();
  const { request, analyses, gaps } = detail;
  const projects = useProjects().data;
  const analysis = currentAnalysis(analyses, request.head_sha);
  const running = analyses.find((a) => a.status === "running");
  const job = useLatestJob(ANALYSIS_JOB, request.id);
  const analyze = useAnalyzeBotRequest();
  const refresh = useRefreshBotRequest();
  const released = useMarkBotRequestReleased();
  const url = externalHttpsUrl(pullUrl(request.pull));
  const nameOf = (id: string) =>
    analysis?.targets.find((target) => target.project_id === id)?.name ?? projectName(projects, id);
  const pending = gaps.filter((g) => isPendingGap(g.state));
  const settled = gaps.filter((g) => !isPendingGap(g.state));
  const previous = analyses.filter((a) => a.id !== analysis?.id);
  const actionError = analyze.error ?? refresh.error ?? released.error;

  return (
    <article aria-label={t("docbot.report.label", { pull: pullLabel(request.pull) })} className="flex min-w-0 flex-col gap-5">
      <header className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <h2 className="min-w-0 text-base font-semibold">
            {url ? (
              <a href={url.href} className="hover:text-primary no-underline hover:underline"
                onClick={(e) => { e.preventDefault(); void openExternal(url.href); }}>
                {pullLabel(request.pull)} <ExternalLinkIcon aria-hidden className="inline size-3.5" />
              </a>
            ) : pullLabel(request.pull)}
          </h2>
          <RequestStateBadge state={request.state} />
          <VerdictBadge verdict={analysis?.report?.verdict ?? request.verdict} />
        </div>
        {request.title && <p className="text-sm">{request.title}</p>}
        <p className="text-muted-fg flex flex-wrap gap-x-3 gap-y-1 text-xs tabular-nums">
          {analysis && <span>{t("docbot.report.analyzedAt", { sha: shortSha(analysis.head_sha) })}</span>}
          {analysis?.base_sha && <span>{t("docbot.report.base", { sha: shortSha(analysis.base_sha) })}</span>}
          {request.head_sha && analysis && request.head_sha !== analysis.head_sha && (
            <span className="text-cancelled">{t("docbot.report.newHead", { sha: shortSha(request.head_sha) })}</span>
          )}
          {analysis?.cost_usd != null && (
            <span title={analysis.cost_estimated ? t("docbot.report.costEstimated") : undefined}>
              {analysis.cost_estimated ? `~${money(analysis.cost_usd)}` : money(analysis.cost_usd)}
            </span>
          )}
          {analysis?.model && <span>{analysis.model}</span>}
          {analysis?.finished_at && <span title={dateTime(analysis.finished_at)}>{relative(analysis.finished_at, Date.now())}</span>}
          {request.release_tag && <span>{t("docbot.report.release", { tag: request.release_tag })}</span>}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button {...reanalyzeAction.button(() => analyze.mutate({ id: request.id, force: true }), { disabled: !!running || analyze.isPending })}>
            <ScanSearchIcon aria-hidden className="size-4" /> <span>{t("docbot.report.reanalyze")}</span>
          </Button>
          <Button {...refreshAction.button(() => refresh.mutate(request.id), { disabled: refresh.isPending })}>
            <RefreshCwIcon aria-hidden className={cx("size-4", refresh.isPending && "animate-spin motion-reduce:animate-none")} />
            <span>{t("docbot.report.refresh")}</span>
          </Button>
          {canMarkReleased(request) && (
            <Button {...markReleasedAction.button(() => released.mutate(request.id), { disabled: released.isPending })}>
              <RocketIcon aria-hidden className="size-4" /> <span>{t("docbot.markReleased")}</span>
            </Button>
          )}
        </div>
        {actionError && <p role="alert" className="text-failed text-sm break-words">{actionError.message}</p>}
      </header>

      {running && <JobStatusLine job={job} text={t("docbot.report.running", { sha: shortSha(running.head_sha) })} />}

      {!analysis ? (
        <p className="text-muted-fg text-sm">{t("docbot.report.noAnalysis")}</p>
      ) : analysis.status !== "done" && analysis.status !== "running" ? (
        <p role="alert" className="text-failed text-sm break-words">
          {t(`docbot.analysisStatus.${analysis.status}`)}{analysis.error ? `: ${analysis.error}` : ""}
        </p>
      ) : null}

      {analysis?.report?.summary && <p className="text-sm whitespace-pre-wrap break-words">{analysis.report.summary}</p>}

      {analysis && analysis.targets.length > 0 && <Coverage targets={analysis.targets} />}

      {analysis?.report && analysis.report.facts.length > 0 && (
        <section aria-labelledby="docbot-facts" className="flex flex-col gap-2">
          <h3 id="docbot-facts" className="text-sm font-medium">{t("docbot.report.facts")}</h3>
          <ul className="flex flex-col gap-2">
            {analysis.report.facts.map((fact) => (
              <li key={fact.subject} className="flex flex-col gap-1 text-sm">
                <span>
                  <span className="font-medium">{fact.subject}</span>
                  {(fact.before || fact.after) && (
                    <span className="text-muted-fg"> · {fact.before ?? "?"} → <span className="text-fg">{fact.after ?? "?"}</span></span>
                  )}
                </span>
                {fact.evidence.length === 0 ? (
                  <span className="text-cancelled text-xs">{t("docbot.report.noEvidence")}</span>
                ) : (
                  fact.evidence.map((c) => <CitationLine key={citationKey(c)} citation={c} />)
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      <section aria-labelledby="docbot-gaps" className="flex flex-col gap-2">
        <h3 id="docbot-gaps" className="text-sm font-medium">{t("docbot.report.gaps", { count: pending.length })}</h3>
        {pending.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("docbot.report.noGaps")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {pending.map((gap) => <GapCard key={gap.id} gap={gap} targetName={nameOf(gap.target_project)} />)}
          </ul>
        )}
      </section>

      {analysis?.report && analysis.report.covered.length > 0 && (
        <section aria-labelledby="docbot-covered" className="flex flex-col gap-2">
          <h3 id="docbot-covered" className="text-sm font-medium">{t("docbot.report.covered")}</h3>
          <ul className="flex flex-col gap-1">
            {analysis.report.covered.map((c) => (
              <li key={citationKey(c.citation)} className="flex flex-col gap-0.5 text-sm">
                <span>{nameOf(c.citation.project_id)} · {c.subject}</span>
                <CitationLine citation={c.citation} />
              </li>
            ))}
          </ul>
        </section>
      )}

      {analysis?.report?.no_impact_reason && (
        <p className="text-muted-fg text-sm">{t("docbot.report.noImpact", { reason: analysis.report.no_impact_reason })}</p>
      )}
      {analysis?.report && analysis.report.missing.length > 0 && (
        <section aria-labelledby="docbot-missing" className="flex flex-col gap-1">
          <h3 id="docbot-missing" className="text-sm font-medium">{t("docbot.report.missing")}</h3>
          <ul className="list-disc ps-5 text-sm">
            {analysis.report.missing.map((m) => <li key={m}>{m}</li>)}
          </ul>
        </section>
      )}

      {settled.length > 0 && (
        <details className="border-line rounded-lg border p-3">
          <summary className="cursor-pointer text-sm font-medium">{t("docbot.report.settledGaps", { count: settled.length })}</summary>
          <ul className="mt-2 flex flex-col gap-2">
            {settled.map((gap) => <GapCard key={gap.id} gap={gap} targetName={nameOf(gap.target_project)} />)}
          </ul>
        </details>
      )}

      {analysis && analysis.rejected.length > 0 && (
        <details className="border-line rounded-lg border p-3">
          <summary className="cursor-pointer text-sm font-medium">{t("docbot.report.rejected", { count: analysis.rejected.length })}</summary>
          <p className="text-muted-fg mt-1 text-xs">{t("docbot.report.rejectedHint")}</p>
          <ul className="mt-2 flex flex-col gap-2">
            {analysis.rejected.map((r) => (
              <li key={`${citationKey(r.citation)}|${r.reason}`} className="flex flex-col gap-0.5 text-sm">
                <CitationLine citation={r.citation} />
                <span className="text-failed text-xs">{r.reason}</span>
              </li>
            ))}
          </ul>
        </details>
      )}

      {previous.length > 0 && <PreviousAnalyses analyses={previous} />}

      <History botId={request.bot_id} requestId={request.id} gaps={gaps} />
    </article>
  );
}

const citationKey = (c: Citation) => `${c.project_id}|${c.sha}|${c.path}|${c.start_line}-${c.end_line}`;

function CitationLine({ citation }: { citation: Citation }) {
  return (
    <span className="flex flex-col gap-0.5">
      <code className="text-muted-fg font-mono text-xs break-all">{citationLabel(citation)}</code>
      {citation.quote && (
        <span className="border-line border-l-2 ps-2 font-mono text-xs whitespace-pre-wrap break-words">{citation.quote}</span>
      )}
    </span>
  );
}

/**
 * Cobertura por destino. "Não consultado" (não deu para ler) é bem diferente de "consultado, sem menção":
 * borda tracejada, ícone de aviso e o erro, e nunca conta como coberto.
 */
function Coverage({ targets }: { targets: TargetCoverage[] }) {
  const { t } = useTranslation();
  return (
    <section aria-labelledby="docbot-coverage" className="flex flex-col gap-2">
      <h3 id="docbot-coverage" className="text-sm font-medium">{t("docbot.report.coverage")}</h3>
      <ul className="grid gap-2 [grid-template-columns:repeat(auto-fill,minmax(16rem,1fr))]">
        {targets.map((target) => {
          const unreachable = target.state === "unreachable";
          return (
            <li
              key={target.project_id}
              aria-label={target.name}
              className={cx("flex flex-col gap-1 rounded-lg border p-3 text-sm", unreachable ? "border-cancelled/60 border-dashed" : "border-line")}
            >
              <span className="flex flex-wrap items-center gap-2">
                {unreachable ? (
                  <AlertTriangleIcon aria-hidden className="text-cancelled size-3.5" />
                ) : target.state === "consulted_silent" || target.state === "no_impact" ? (
                  <CircleSlashIcon aria-hidden className="text-muted-fg size-3.5" />
                ) : (
                  <CheckIcon aria-hidden className="text-muted-fg size-3.5" />
                )}
                <span className="font-medium">{target.name}</span>
                {target.role && <span className="text-muted-fg text-xs">{target.role}</span>}
                <span className="ml-auto"><CoverageBadge state={target.state} /></span>
              </span>
              {unreachable ? (
                <span className="text-cancelled text-xs break-words">{target.error ?? t("docbot.coverage.unreachableHint")}</span>
              ) : (
                <span className="text-muted-fg text-xs tabular-nums">
                  {t("docbot.coverage.read", { count: target.files, sha: shortSha(target.sha) })}
                  {target.truncated && ` · ${t("docbot.coverage.truncated")}`}
                </span>
              )}
              {target.remote_sha && (
                <span className="text-cancelled text-xs">{t("docbot.coverage.stale", { sha: shortSha(target.remote_sha) })}</span>
              )}
              {!unreachable && target.error && <span className="text-cancelled text-xs break-words">{target.error}</span>}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function PreviousAnalyses({ analyses }: { analyses: Analysis[] }) {
  const { t } = useTranslation();
  return (
    <details className="border-line rounded-lg border p-3">
      <summary className="cursor-pointer text-sm font-medium">{t("docbot.report.previous", { count: analyses.length })}</summary>
      <ul className="mt-2 flex flex-col gap-1 text-xs tabular-nums">
        {analyses.map((a) => (
          <li key={a.id} className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <code className="font-mono">@{shortSha(a.head_sha)}</code>
            {a.status === "done" ? <VerdictBadge verdict={a.report?.verdict ?? null} /> : (
              <span className={a.status === "running" ? "text-running" : "text-failed"}>{t(`docbot.analysisStatus.${a.status}`)}</span>
            )}
            {a.superseded_by && <span className="text-muted-fg">{t("docbot.report.superseded")}</span>}
            <span className="text-muted-fg" title={dateTime(a.started_at)}>{relative(a.started_at, Date.now())}</span>
            {a.cost_usd != null && <span className="text-muted-fg">{money(a.cost_usd)}</span>}
          </li>
        ))}
      </ul>
    </details>
  );
}

function History({ botId, requestId, gaps }: { botId: string; requestId: string; gaps: Gap[] }) {
  const { t, i18n } = useTranslation();
  const events = useBotEvents(botId, requestId);
  const detailed = showsEventText(i18n.language);
  const list = events.data ?? [];
  const pathOf = (event: BotEvent) => gaps.find((g) => g.id === event.gap_id)?.path;
  return (
    <details className="border-line rounded-lg border p-3">
      <summary className="cursor-pointer text-sm font-medium">{t("docbot.report.history", { count: list.length })}</summary>
      {events.isError && <p role="alert" className="text-failed mt-2 text-xs">{events.error.message}</p>}
      {list.length === 0 && events.isSuccess && <p className="text-muted-fg mt-2 text-xs">{t("docbot.report.noHistory")}</p>}
      <ol className="mt-2 flex flex-col gap-1 text-xs">
        {list.map((event) => (
          <li key={event.id} className="flex flex-wrap gap-x-2">
            <span className="text-muted-fg tabular-nums" title={dateTime(event.at)}>{relative(event.at, Date.now())}</span>
            <span className={detailed ? "text-muted-fg" : undefined}>{t(`docbot.event.${event.kind}`)}</span>
            {detailed && <span className="break-words">{event.text}</span>}
            {pathOf(event) && <code className="text-muted-fg font-mono">{pathOf(event)}</code>}
          </li>
        ))}
      </ol>
    </details>
  );
}
