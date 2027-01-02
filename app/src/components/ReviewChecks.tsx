// O que os plugins acharam no diff da tarefa (capacidade `review_checks`). Informa, e não trava o merge.
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { RefreshCwIcon } from "lucide-react";
import { api } from "@/api";
import { FindingList } from "@/components/ReviewFormCard";
import { offers, useProviders } from "@/lib/providers";

/** `enabled`: com o diff à vista. Sem plugin que confira, nada aparece nem é perguntado. */
export function ReviewChecks({ taskId, enabled }: { taskId: string; enabled: boolean }) {
  const { t } = useTranslation();
  const offered = useProviders().data?.some((provider) => offers(provider, "review_checks")) ?? false;
  const queryKey = ["review-checks", taskId] as const;
  const checks = useQuery({ queryKey, queryFn: () => api.reviewChecks(taskId), enabled: enabled && offered, retry: false, staleTime: 30_000 });
  const again = useQuery({ queryKey: [...queryKey, "refresh"], queryFn: () => api.reviewChecks(taskId, true), enabled: false, retry: false });
  if (!offered) return null;
  const busy = checks.isFetching || again.isFetching;
  // A mais nova das duas: pedir de novo não troca a resposta por uma tela vazia.
  const latest = again.dataUpdatedAt > checks.dataUpdatedAt ? again : checks;
  const error = latest.error ?? checks.error;
  return (
    <section aria-label={t("reviewChecks.title")} className="border-line flex flex-col gap-3 rounded-lg border p-3 text-xs">
      <header className="flex items-center gap-2">
        <h3 className="me-auto font-semibold">{t("reviewChecks.title")}</h3>
        <Button className="h-auto px-2 py-1 text-xs" disabled={busy} onClick={() => void again.refetch()}>
          <RefreshCwIcon aria-hidden className="size-3.5" /> {t("reviewChecks.again")}
        </Button>
      </header>
      {busy && !latest.data && <p role="status" className="av-shimmer text-muted-fg">{t("reviewChecks.loading")}</p>}
      {error && <p role="alert" className="text-failed">{error.message}</p>}
      {latest.data?.map((check) => (
        <div key={check.provider} className="flex flex-col gap-2">
          <h4 className="font-medium">{check.label}{check.summary && <span className="text-muted-fg font-normal"> · {check.summary}</span>}</h4>
          {check.error ? <p role="alert" className="text-failed wrap-anywhere">{check.error}</p>
            : check.findings.length > 0 ? <FindingList findings={check.findings} />
            : <p className="text-muted-fg">{t("reviewChecks.clean")}</p>}
        </div>
      ))}
    </section>
  );
}
