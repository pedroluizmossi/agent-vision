import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import {
  BookOpenIcon, ChevronDownIcon, DatabaseIcon, ExternalLinkIcon, FileCodeIcon, PackageIcon, RefreshCwIcon, SendIcon, ShieldAlertIcon,
  UsersIcon, WrenchIcon,
} from "lucide-react";
import type { CodeIndexOverview, Project } from "@/api";
import { lineReference } from "@/lib/ask-agent";
import { drift, outdatedPrompt, useProjectCodeIndex, vulnPrompt } from "@/lib/code-index";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { relative } from "@/lib/format";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { DelegateDependentsDialog } from "./DelegateDependentsDialog";
import { defineControl } from "@/lib/control-actions";

const retryAction = defineControl("projectCodeIndex.retry", "codeIndex.retry");
const refreshAction = defineControl("projectCodeIndex.refresh", "codeIndex.refresh");
const askFileAction = defineControl("projectCodeIndex.askFile", "codeIndex.askFile");
const showLessAction = defineControl("projectCodeIndex.showLess", "codeIndex.showLess");
const openTrackerAction = defineControl("projectCodeIndex.openTracker", "codeIndex.openTracker");
const delegateFixAction = defineControl("projectCodeIndex.delegateFix", "codeIndex.delegateFix");
const delegateUpdateAction = defineControl("projectCodeIndex.delegateUpdate", "codeIndex.delegateUpdate");


/** Quantas bibliotecas vulneráveis aparecem antes de "Mostrar todas". */
const VULNS_VISIBLE = 4;
/** Acima disso o resumo começa recolhido em três linhas. */
const LONG_SUMMARY = 240;

/**
 * O que o code-index sabe do repositório do projeto. Só aparece com a integração configurada
 * (Configurações → Integrações) e o projeto com remote do GitHub ou do Azure DevOps.
 * Tudo o que vem do índice é mostrado como texto: resumos e títulos não são confiáveis.
 */
export function ProjectCodeIndex({ project }: { project: Project }) {
  const { t } = useTranslation();
  const index = useProjectCodeIndex(project.id);
  const data = index.data;

  if (index.isPending) {
    return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("codeIndex.loading")}</p>;
  }
  if (index.isError) {
    return (
      <section aria-labelledby="pv-code-index" className="flex flex-wrap items-center gap-2 text-sm">
        <h2 id="pv-code-index" className="font-medium">{t("codeIndex.title")}</h2>
        <p role="alert" className="text-failed">{t("codeIndex.error", { message: index.error.message })}</p>
        <Button {...retryAction.button(() => index.refresh.mutate(), { disabled: index.refresh.isPending })}>
          <RefreshCwIcon aria-hidden /> {t("codeIndex.retry")}
        </Button>
      </section>
    );
  }
  if (!data || data.status === "disabled" || data.status === "not_configured" || data.status === "no_remote") return null;
  if (data.status === "not_indexed") {
    return <p className="text-muted-fg text-sm">{t("codeIndex.notIndexed", { remote: data.remote })}</p>;
  }
  return <Overview project={project} overview={data} refreshing={index.refresh.isPending} onRefresh={() => index.refresh.mutate()} refreshError={index.refresh.error?.message ?? null} />;
}

function Overview({ project, overview, refreshing, onRefresh, refreshError }: {
  project: Project;
  overview: CodeIndexOverview;
  refreshing: boolean;
  onRefresh: () => void;
  refreshError: string | null;
}) {
  const { t } = useTranslation();
  const { repo } = overview;
  const delegate = (prompt: string) => runAction("tasks.delegate", { kind: "prefill", prompt, cwd: project.path });

  return (
    <section aria-labelledby="pv-code-index" className="border-line flex flex-col gap-4 rounded-lg border p-4">
      <header className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex min-w-0 items-center gap-2">
            <h2 id="pv-code-index" className="flex shrink-0 items-center gap-2 text-sm font-medium">
              <DatabaseIcon aria-hidden className="text-muted-fg size-4" /> {t("codeIndex.title")}
            </h2>
            <span className="text-muted-fg truncate font-mono text-xs">{repo.display_name}</span>
          </div>
          <Meta overview={overview} />
        </div>
        <Button aria-label={t("codeIndex.refresh")} title={t("codeIndex.refresh")} {...refreshAction.button(onRefresh, { disabled: refreshing })}
          className="shrink-0 border-transparent bg-transparent">
          <RefreshCwIcon aria-hidden className={cx(refreshing && "animate-spin")} />
        </Button>
      </header>
      {refreshError && <p role="alert" className="text-failed text-sm">{t("codeIndex.error", { message: refreshError })}</p>}

      <Summary text={repo.summary} />

      <div className="grid gap-3 md:grid-cols-3">
        <Panel icon={<FileCodeIcon aria-hidden />} title={t("codeIndex.start")} labelId="pv-ci-start"
          hint={overview.central_files.length > 0 ? t("codeIndex.startHint") : undefined}>
          {overview.central_files.length > 0 ? (
            <ul className="-mx-1.5 flex flex-col">
              {overview.central_files.map((f) => {
                const reference = f.line ? lineReference(f.path, f.line, f.line) : f.path;
                return (
                  <li key={f.path}>
                    <button
                      type="button"
                      title={f.symbol ? `${f.path}\n${f.symbol}` : f.path}
                      aria-label={t("codeIndex.askFile", { path: f.path })}
                      className="hover:bg-muted flex w-full min-w-0 items-center gap-2 rounded px-1.5 py-1 text-start"
                      {...askFileAction.button(() => delegate(`${t("taskFiles.askHeader", { reference })}\n\n`))}
                    >
                      <span className="min-w-0 flex-1 truncate font-mono text-xs">{basenameOf(f.path)}</span>
                      <span className="text-muted-fg shrink-0 text-xs tabular-nums">{t("codeIndex.callers", { count: f.callers })}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          ) : overview.entrypoints.length > 0 ? (
            <ul className="flex flex-col gap-1 font-mono text-xs">
              {overview.entrypoints.map((path) => <li key={path} className="truncate" title={path}>{path}</li>)}
            </ul>
          ) : (
            <Empty>{t("codeIndex.noCentral")}</Empty>
          )}
        </Panel>

        <Panel icon={<BookOpenIcon aria-hidden />} title={t("codeIndex.docs")} labelId="pv-ci-docs"
          footer={[
            overview.docs_total > overview.docs.length && t("codeIndex.moreDocs", { count: overview.docs_total - overview.docs.length }),
            overview.api_pages > 0 && t("codeIndex.apiPages", { count: overview.api_pages }),
          ]}>
          {overview.docs.length === 0 && overview.api_pages === 0 ? (
            <Empty>{t("codeIndex.noDocs")}</Empty>
          ) : (
            <ul className="flex flex-col gap-1 text-sm">
              {overview.docs.map((doc) => {
                const url = externalHttpsUrl(doc.url);
                return (
                  <li key={`${doc.title}|${doc.url ?? ""}`} className="min-w-0 truncate" title={doc.title}>
                    {url ? (
                      <a href={url.href} className="hover:text-primary no-underline hover:underline"
                        onClick={(e) => { e.preventDefault(); void openExternal(url.href); }}>
                        {doc.title}
                      </a>
                    ) : <span className="text-muted-fg">{doc.title}</span>}
                  </li>
                );
              })}
            </ul>
          )}
        </Panel>

        <Panel icon={<UsersIcon aria-hidden />} title={t("codeIndex.usedBy")} labelId="pv-ci-used-by"
          footer={[
            overview.used_by_total > overview.used_by.length && t("codeIndex.moreUsedBy", { count: overview.used_by_total - overview.used_by.length }),
            overview.uses > 0 && t("codeIndex.uses", { count: overview.uses }),
          ]}>
          {overview.used_by.length === 0 ? (
            <Empty>{t("codeIndex.usedByNone")}</Empty>
          ) : (
            <ul className="flex flex-col gap-1.5">
              {overview.used_by.map((d) => {
                const lib = d.libs.find((l) => l.behind) ?? d.libs[0];
                return (
                  <li key={d.name} className="flex min-w-0 flex-col">
                    {d.project_id ? (
                      <Link to="/projects/$projectId" params={{ projectId: d.project_id }} title={t("codeIndex.openProject", { name: d.project_name })}
                        className="hover:text-primary truncate font-mono text-xs no-underline hover:underline">
                        {d.display_name}
                      </Link>
                    ) : (
                      <span className="truncate font-mono text-xs" title={d.name}>{d.display_name}</span>
                    )}
                    {lib && (
                      <span className={cx("truncate text-xs", lib.behind ? "text-queued" : "text-muted-fg")} title={lib.lib}>
                        {lib.behind && lib.latest
                          ? t("codeIndex.dependentBehind", { version: lib.version ?? "?", latest: lib.latest })
                          : t("codeIndex.dependentUses", { version: lib.version ?? "?" })}
                      </span>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          <DelegateDependentsDialog source={repo.display_name} dependents={overview.used_by} />
        </Panel>
      </div>

      <Vulnerabilities overview={overview} onDelegate={delegate} />

      <OutdatedLibs overview={overview} onDelegate={delegate} />

      {overview.partial.length > 0 && (
        <p className="text-muted-fg text-xs">
          {t("codeIndex.partial", { sections: overview.partial.map((s) => t(`codeIndex.section.${s}`, { defaultValue: s })).join(", ") })}
        </p>
      )}
    </section>
  );
}

/** Dono no DDD, camada, linguagem, commit indexado e onde o HEAD local está em relação a ele. */
function Meta({ overview }: { overview: CodeIndexOverview }) {
  const { t } = useTranslation();
  const { repo, local } = overview;
  const position = drift(overview);
  const driftText = {
    same: t("codeIndex.drift.same"),
    ahead: t("codeIndex.drift.ahead", { count: local?.ahead ?? 0 }),
    behind: t("codeIndex.drift.behind", { count: local?.behind ?? 0 }),
    diverged: t("codeIndex.drift.diverged", { ahead: local?.ahead ?? 0, behind: local?.behind ?? 0 }),
    unknown: t("codeIndex.drift.unknown"),
  }[position];
  const facts = [
    repo.layer,
    repo.language,
    repo.files > 0 ? t("codeIndex.files", { count: repo.files }) : null,
    repo.commit ? t("codeIndex.indexedAt", { commit: repo.commit.slice(0, 7), when: repo.indexed_at ? relative(repo.indexed_at, Date.now()) : "" }) : null,
  ].filter((f): f is string => !!f);

  return (
    <div className="flex flex-col gap-1.5 text-xs">
      {repo.owners.length > 0 && (
        <ul aria-label={t("codeIndex.owners")} className="flex flex-wrap gap-1">
          {repo.owners.map((owner) => (
            <li key={owner} className="bg-muted rounded-pill px-2 py-0.5 font-mono">{owner}</li>
          ))}
        </ul>
      )}
      <p className="text-muted-fg flex flex-wrap items-center gap-x-1.5 gap-y-1">
        {facts.map((fact, i) => (
          <span key={fact} className="inline-flex items-center gap-1.5">
            {i > 0 && <span aria-hidden>·</span>}
            {fact}
          </span>
        ))}
        {repo.commit && (
          <span className="inline-flex items-center gap-1.5">
            <span aria-hidden>·</span>
            <span aria-hidden className={cx("rounded-pill size-1.5", {
              same: "bg-completed", ahead: "bg-queued", behind: "bg-queued", diverged: "bg-queued", unknown: "bg-muted-fg",
            }[position])} />
            {driftText}
          </span>
        )}
        {repo.card_stale && (
          <span className="bg-queued/15 text-queued rounded-pill px-2 py-0.5">{t("codeIndex.cardStale")}</span>
        )}
      </p>
    </div>
  );
}

function Summary({ text }: { text: string | null }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  if (!text) return <p className="text-muted-fg text-sm">{t("codeIndex.summaryMissing")}</p>;
  const long = text.length > LONG_SUMMARY;
  return (
    <div className="flex flex-col items-start gap-1">
      <p className={cx("text-sm leading-relaxed whitespace-pre-line", long && !open && "line-clamp-3")}>{text}</p>
      {long && (
        <button type="button" className="text-muted-fg hover:text-fg text-xs" aria-expanded={open} {...showLessAction.button(() => setOpen(!open))}>
          {open ? t("codeIndex.showLess") : t("codeIndex.showMore")}
        </button>
      )}
    </div>
  );
}

function Panel({ icon, title, labelId, hint, footer, children }: {
  icon: ReactNode;
  title: string;
  labelId: string;
  hint?: string;
  footer?: (string | false)[];
  children: ReactNode;
}) {
  const notes = (footer ?? []).filter((n): n is string => !!n);
  return (
    <section aria-labelledby={labelId} className="bg-muted/40 flex min-w-0 flex-col gap-2 rounded-md p-3">
      <div className="flex flex-col gap-0.5">
        <h3 id={labelId} className="flex items-center gap-1.5 text-sm font-medium [&>svg]:text-muted-fg [&>svg]:size-3.5">
          {icon} {title}
        </h3>
        {hint && <p className="text-muted-fg text-xs">{hint}</p>}
      </div>
      {children}
      {notes.length > 0 && (
        <p className="text-muted-fg mt-auto flex flex-col pt-1 text-xs">
          {notes.map((n) => <span key={n}>{n}</span>)}
        </p>
      )}
    </section>
  );
}

function Empty({ children }: { children: ReactNode }) {
  return <p className="text-muted-fg text-sm">{children}</p>;
}

const LEVELS = ["critical", "high", "medium", "low"] as const;
type Level = (typeof LEVELS)[number];

const LEVEL_STYLE: Record<Level, string> = {
  critical: "bg-failed/20 text-failed font-semibold",
  high: "bg-failed/10 text-failed",
  medium: "bg-queued/15 text-queued",
  low: "bg-muted text-muted-fg",
};

const levelOf = (worst: string | null): Level | null => {
  const level = worst?.toLowerCase();
  return LEVELS.find((l) => l === level) ?? null;
};

function Vulnerabilities({ overview, onDelegate }: { overview: CodeIndexOverview; onDelegate: (prompt: string) => void }) {
  const { t } = useTranslation();
  const [showAll, setShowAll] = useState(false);
  const vulns = overview.vulnerabilities;
  if (!vulns) return null;
  const totals: Record<Level, number> = { critical: vulns.critical, high: vulns.high, medium: vulns.medium, low: vulns.low };
  const clean = LEVELS.every((l) => totals[l] === 0) && vulns.libs.length === 0;
  const tracker = externalHttpsUrl(vulns.project_url);
  const visible = vulns.libs.slice(0, VULNS_VISIBLE);
  const hidden = vulns.libs.slice(VULNS_VISIBLE);

  return (
    <section aria-labelledby="pv-ci-vulns" className="border-line flex flex-col gap-3 rounded-md border p-3">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h3 id="pv-ci-vulns" className="flex items-center gap-1.5 text-sm font-medium">
          <ShieldAlertIcon aria-hidden className={cx("size-3.5", clean ? "text-muted-fg" : "text-failed")} /> {t("codeIndex.vulns")}
        </h3>
        {!clean && (
          <ul aria-label={t("codeIndex.vulnsBySeverity")} className="flex flex-wrap gap-1.5 text-xs">
            {LEVELS.filter((l) => totals[l] > 0).map((l) => (
              <li key={l} className={cx("rounded-pill px-2 py-0.5 tabular-nums", LEVEL_STYLE[l])}>
                {t(`codeIndex.severity.${l}`, { count: totals[l] })}
              </li>
            ))}
          </ul>
        )}
        <div className="ms-auto flex flex-wrap gap-2">
          {tracker && (
            <Button className="border-transparent bg-transparent" {...openTrackerAction.button(() => void openExternal(tracker.href))}>
              <ExternalLinkIcon aria-hidden /> {t("codeIndex.openTracker")}
            </Button>
          )}
          {vulns.libs.length > 0 && (
            <Button {...delegateFixAction.button(() => onDelegate(vulnPrompt(overview.repo.display_name, vulns, {
              intro: (repo) => t("codeIndex.fixIntro", { repo }),
              instructions: t("codeIndex.fixInstructions"),
            })))}>
              <WrenchIcon aria-hidden /> {t("codeIndex.delegateFix")}
            </Button>
          )}
        </div>
      </header>

      {clean ? (
        <Empty>{t("codeIndex.vulnsNone")}</Empty>
      ) : (
        <Collapsible open={showAll} onOpenChange={setShowAll}>
          <ul className="flex flex-col">
            {visible.map((lib) => <VulnRow key={`${lib.lib}@${lib.version ?? ""}`} lib={lib} />)}
          </ul>
          {hidden.length > 0 && (
            <>
              <CollapsiblePanel>
                <ul className="flex flex-col">
                  {hidden.map((lib) => <VulnRow key={`${lib.lib}@${lib.version ?? ""}`} lib={lib} />)}
                </ul>
              </CollapsiblePanel>
              <CollapsibleTrigger className="text-muted-fg hover:text-fg mt-1 h-auto gap-1 border-0 bg-transparent px-0 text-xs">
                <ChevronDownIcon aria-hidden className={cx("size-3.5 transition-transform", showAll && "rotate-180")} />
                {showAll ? t("codeIndex.showFewerVulns") : t("codeIndex.showAllVulns", { count: vulns.libs.length })}
              </CollapsibleTrigger>
            </>
          )}
        </Collapsible>
      )}

      {vulns.stale && vulns.fetched_at && (
        <p className="text-muted-fg text-xs">{t("codeIndex.vulnsStale", { when: relative(vulns.fetched_at, Date.now()) })}</p>
      )}
    </section>
  );
}

function OutdatedLibs({ overview, onDelegate }: { overview: CodeIndexOverview; onDelegate: (prompt: string) => void }) {
  const { t } = useTranslation();
  const [showAll, setShowAll] = useState(false);
  const libs = overview.outdated;
  if (libs.length === 0) return null;
  const row = (lib: CodeIndexOverview["outdated"][number]) => (
    <li key={`${lib.repo}|${lib.lib}`} className="border-line grid grid-cols-[minmax(0,1fr)_auto] items-baseline gap-x-3 gap-y-0.5 border-t py-1.5 first:border-t-0">
      <span className="min-w-0 truncate font-mono text-xs" title={lib.lib}>{lib.lib}</span>
      <span className="text-xs tabular-nums">
        <span className="text-muted-fg">{lib.version ?? "?"}</span> → <span className="text-completed">{lib.latest ?? "?"}</span>
      </span>
      <span className="text-muted-fg col-span-2 truncate text-xs">
        {[lib.repo, lib.path && (lib.line ? `${lib.path}:${lib.line}` : lib.path)].filter(Boolean).join(" · ")}
      </span>
    </li>
  );
  return (
    <section aria-labelledby="pv-ci-outdated" className="border-line flex flex-col gap-3 rounded-md border p-3">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h3 id="pv-ci-outdated" className="flex items-center gap-1.5 text-sm font-medium">
          <PackageIcon aria-hidden className="text-queued size-3.5" /> {t("codeIndex.outdated")}
        </h3>
        <span className="bg-queued/15 text-queued rounded-pill px-2 py-0.5 text-xs tabular-nums">
          {t("codeIndex.outdatedCount", { count: libs.length })}
        </span>
        <Button className="ms-auto" {...delegateUpdateAction.button(() => onDelegate(outdatedPrompt(overview.repo.display_name, libs, {
          intro: (repo) => t("codeIndex.outdatedIntro", { repo }),
          instructions: t("codeIndex.outdatedInstructions"),
        })))}>
          <SendIcon aria-hidden /> {t("codeIndex.delegateUpdate")}
        </Button>
      </header>
      <Collapsible open={showAll} onOpenChange={setShowAll}>
        <ul className="flex flex-col">{libs.slice(0, VULNS_VISIBLE).map(row)}</ul>
        {libs.length > VULNS_VISIBLE && (
          <>
            <CollapsiblePanel>
              <ul className="flex flex-col">{libs.slice(VULNS_VISIBLE).map(row)}</ul>
            </CollapsiblePanel>
            <CollapsibleTrigger className="text-muted-fg hover:text-fg mt-1 h-auto gap-1 border-0 bg-transparent px-0 text-xs">
              <ChevronDownIcon aria-hidden className={cx("size-3.5 transition-transform", showAll && "rotate-180")} />
              {showAll ? t("codeIndex.showFewerVulns") : t("codeIndex.showAllVulns", { count: libs.length })}
            </CollapsibleTrigger>
          </>
        )}
      </Collapsible>
    </section>
  );
}

function VulnRow({ lib }: { lib: NonNullable<CodeIndexOverview["vulnerabilities"]>["libs"][number] }) {
  const { t } = useTranslation();
  const level = levelOf(lib.worst);
  return (
    <li className="border-line grid grid-cols-[5.5rem_minmax(0,1fr)] items-baseline gap-x-3 gap-y-0.5 border-t py-1.5 first:border-t-0 sm:grid-cols-[5.5rem_minmax(0,1fr)_auto]">
      <span className={cx("rounded-pill justify-self-start px-2 py-0.5 text-xs", level ? LEVEL_STYLE[level] : "bg-muted text-muted-fg")}>
        {level ? t(`codeIndex.level.${level}`) : (lib.worst ?? "?")}
      </span>
      <span className="min-w-0 truncate font-mono text-xs" title={lib.lib}>
        {lib.lib}
        {lib.version && <span className="text-muted-fg">@{lib.version}</span>}
      </span>
      {lib.ids.length > 0 && (
        <span className="text-muted-fg col-start-2 truncate text-xs sm:col-start-auto" title={lib.ids.join(", ")}>
          {lib.ids.join(", ")}
        </span>
      )}
    </li>
  );
}

function basenameOf(path: string): string {
  return path.split("/").pop() || path;
}
