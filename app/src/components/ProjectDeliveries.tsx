import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { Select, SelectContent, SelectItem, SelectLabel, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Project } from "@/api";
import { count, money } from "@/lib/format";
import { useCheckSuites, useProjectDeliveries, useSetProjectCheck } from "@/lib/daemon";
import { AgentChip } from "./StatusBadge";

const NO_SUITE = "none";
const CUSTOM_SUITE = "custom";

/**
 * O que aconteceu com as entregas das tarefas planejadas, por CLI e modelo, e a suíte que o daemon roda antes
 * de aceitar a declaração. É registro: nada no app escolhe agent por estes números.
 */
export function ProjectDeliveries({ project }: { project: Project }) {
  const deliveries = useProjectDeliveries(project.id);
  const groups = deliveries.data ?? [];
  const { t } = useTranslation();
  const setCheck = useSetProjectCheck();
  const suites = useCheckSuites();
  const options = [
    { value: NO_SUITE, label: t("deliveries.noSuite") }, ...suites,
    { value: CUSTOM_SUITE, label: t("deliveries.customSuite") },
  ];
  // O comando próprio só vale depois de salvo: escolher "outro comando" abre o campo, sem gravar nada.
  const [custom, setCustom] = useState<string | null>(null);
  const selected = custom != null ? CUSTOM_SUITE : project.check ?? NO_SUITE;
  const command = custom ?? project.check_command ?? "";
  const save = (check: string | null, line?: string) => setCheck.mutate({ id: project.id, check, command: line }, {
    onSuccess: () => setCustom(null),
    onError: (error: Error) => toast.error(t("deliveries.suiteError"), { description: error.message }),
  });
  const of = (part: number, whole: number) => (whole === 0 ? "—" : `${count(part)}/${count(whole)}`);
  return (
    <section aria-labelledby="pv-deliveries" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0">
          <h2 id="pv-deliveries" className="text-sm font-medium">{t("deliveries.title")}</h2>
          <p className="text-muted-fg text-xs">{t("deliveries.hint")}</p>
        </div>
        {/* Não use um <label> em volta: a lista abre dentro dele, e escolher uma opção clicaria de novo no seletor. */}
        <div className="flex min-w-0 flex-col gap-1 text-xs">
          <Select value={selected} items={options} disabled={setCheck.isPending}
            onValueChange={(value) => {
              if (!value) return;
              if (value === CUSTOM_SUITE) setCustom(project.check_command ?? "");
              else save(value === NO_SUITE ? null : value);
            }}>
            <SelectLabel className="text-muted-fg font-normal">{t("deliveries.suite")}</SelectLabel>
            <SelectTrigger><SelectValue /></SelectTrigger>
            <SelectContent>{options.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}</SelectContent>
          </Select>
          {selected === CUSTOM_SUITE && (
            <form className="flex gap-1" onSubmit={(event) => {
              event.preventDefault();
              if (command.trim()) save(CUSTOM_SUITE, command.trim());
            }}>
              <Input className="min-w-0 flex-1 font-mono text-xs" aria-label={t("deliveries.command")}
                placeholder="pnpm test" value={command} onValueChange={setCustom} />
              <Button type="submit" disabled={setCheck.isPending || !command.trim() || command.trim() === project.check_command}>
                {t("deliveries.saveCommand")}
              </Button>
            </form>
          )}
        </div>
      </div>
      {deliveries.isLoadingError ? <p role="alert">{deliveries.error.message}</p> : deliveries.isPending ? null : groups.length === 0 ? <p className="text-muted-fg text-sm">{t("deliveries.empty")}</p> : (
        <div className="overflow-x-auto">
          <table aria-labelledby="pv-deliveries" className="w-full text-left text-sm">
            <thead className="text-muted-fg text-xs">
              <tr>
                <th className="py-1 font-medium">{t("deliveries.col.group")}</th>
                {(["delivered", "accepted", "firstTry", "returned", "checks", "reviews", "cost"] as const).map((key) => (
                  <th key={key} className="py-1 ps-3 text-right font-medium whitespace-nowrap">{t(`deliveries.col.${key}`)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {groups.map((g) => (
                <tr key={`${g.agent} ${g.model ?? ""}`} className="border-line border-t">
                  <td className="py-1">
                    <span className="flex min-w-0 items-center gap-2">
                      <AgentChip agent={g.agent} />
                      <span className="truncate font-mono text-xs">{g.model ?? t("usage.defaultModel")}</span>
                    </span>
                  </td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.delivered)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.accepted)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.first_try, g.accepted)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.returned)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.checks_first, g.checks)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.reviews_approved, g.reviews)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums whitespace-nowrap">
                    {g.accepted_cost == null || g.accepted === 0 ? "—" : money(g.accepted_cost / g.accepted)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
