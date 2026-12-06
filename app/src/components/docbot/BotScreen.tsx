import { useTranslation } from "react-i18next";
import { BookCheckIcon, ScanSearchIcon, SettingsIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import type { DocRequest } from "@/api";
import { RequestStateBadge, VerdictBadge } from "@/components/docbot/DocbotBadges";
import { PendingList } from "@/components/docbot/PendingList";
import { RequestReport } from "@/components/docbot/RequestReport";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { useBot, useBotPending, useBotRequests, useProjects } from "@/lib/daemon";
import { linksSummary, pullLabel, shortSha } from "@/lib/docbot";
import { dateTime, relative } from "@/lib/format";

export type BotTab = "requests" | "pending";

/**
 * A tela de um bot (`#/bots/<id>`): os pedidos (um por PR) com o parecer do escolhido e as pendências.
 * A aba e o pedido abertos ficam na URL (`?tab=pending`, `?request=<id>`).
 */
export function BotScreen({ botId, tab, requestId, onNavigate }: {
  botId: string;
  tab: BotTab;
  requestId: string | undefined;
  onNavigate: (next: { tab?: BotTab; request?: string }) => void;
}) {
  const { t } = useTranslation();
  const bot = useBot(botId);
  const projects = useProjects().data;
  const pending = useBotPending(botId);
  const pendingCount = (pending.data ?? []).reduce((n, group) => n + group.gaps.length, 0);

  if (bot.isError) {
    return <p role="alert" className="text-failed p-8 text-sm">{bot.error.message}</p>;
  }
  if (!bot.data) return <p role="status" className="av-shimmer text-muted-fg p-8 text-sm">{t("docbot.loading")}</p>;
  const summary = linksSummary(bot.data, projects);

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <BookCheckIcon aria-hidden className="text-muted-fg size-5" /> {bot.data.name}
            {bot.data.paused && <span className="bg-muted rounded-pill px-2 py-0.5 text-xs font-normal">{t("docbot.paused")}</span>}
          </h1>
          <p className="text-muted-fg text-xs break-words">{summary || t("docbot.screen.noLinks")}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => runCommand("settings", { tab: "bots" })}>
            <SettingsIcon aria-hidden className="size-4" /> <span>{t("docbot.screen.configure")}</span>
          </Button>
          <Button onClick={() => runCommand("docbot-analyze", { botId })} className="bg-primary text-primary-fg border-primary">
            <ScanSearchIcon aria-hidden className="size-4" /> <span>{t("docbot.screen.analyze")}</span>
          </Button>
        </div>
      </header>

      <Tabs value={tab} onValueChange={(value) => (value === "requests" || value === "pending") && onNavigate({ tab: value, request: requestId })}
        className="flex min-h-0 flex-1 flex-col">
        <TabsList aria-label={t("docbot.screen.tabs")} className="mb-3 shrink-0">
          <TabsTab value="requests">{t("docbot.screen.requests")}</TabsTab>
          <TabsTab value="pending">
            {t("docbot.screen.pending")}
            {pendingCount > 0 && <span className="text-muted-fg ms-1.5 tabular-nums">{pendingCount}</span>}
          </TabsTab>
        </TabsList>
        <TabsPanel value="requests" className="min-h-0 flex-1">
          <RequestsTab botId={botId} requestId={requestId} onOpen={(id) => onNavigate({ tab: "requests", request: id })} />
        </TabsPanel>
        <TabsPanel value="pending" className="min-h-0 flex-1">
          <PendingList botId={botId} onOpen={(id) => onNavigate({ tab: "requests", request: id })} />
        </TabsPanel>
      </Tabs>
    </section>
  );
}

function RequestsTab({ botId, requestId, onOpen }: { botId: string; requestId: string | undefined; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  const requests = useBotRequests(botId);
  const list = requests.data ?? [];
  return (
    <div className="grid min-h-0 gap-4 lg:grid-cols-[minmax(16rem,22rem)_minmax(0,1fr)]">
      <div className="flex min-w-0 flex-col gap-2">
        {requests.isError ? (
          <p role="alert" className="text-failed text-sm">{requests.error.message}</p>
        ) : requests.isPending ? (
          <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
        ) : list.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("docbot.screen.noRequests")}</p>
        ) : (
          <ul aria-label={t("docbot.screen.requests")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {list.map((request) => (
              <RequestRow key={request.id} request={request} selected={request.id === requestId} onOpen={() => onOpen(request.id)} />
            ))}
          </ul>
        )}
      </div>
      <div className="min-w-0">
        {requestId ? <RequestReport key={requestId} requestId={requestId} /> : (
          list.length > 0 && <p className="text-muted-fg text-sm">{t("docbot.screen.pickRequest")}</p>
        )}
      </div>
    </div>
  );
}

function RequestRow({ request, selected, onOpen }: { request: DocRequest; selected: boolean; onOpen: () => void }) {
  const label = pullLabel(request.pull);
  return (
    <li>
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        aria-label={label}
        onClick={onOpen}
        className={cx(
          "flex w-full flex-col gap-1 px-3 py-2 text-left outline-none hover:bg-muted focus-visible:outline-2 focus-visible:outline-primary",
          selected && "bg-primary/5",
        )}
      >
        <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <span className="font-mono text-sm font-medium">{label}</span>
          <RequestStateBadge state={request.state} />
        </span>
        {request.title && <span className="truncate text-xs" title={request.title}>{request.title}</span>}
        <span className="text-muted-fg flex flex-wrap items-center gap-x-2 text-xs tabular-nums">
          <VerdictBadge verdict={request.verdict} />
          {request.head_sha && <code className="font-mono">@{shortSha(request.head_sha)}</code>}
          <span title={dateTime(request.updated_at)}>{relative(request.updated_at, Date.now())}</span>
        </span>
      </button>
    </li>
  );
}
