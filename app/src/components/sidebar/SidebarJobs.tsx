import { useTranslation } from "react-i18next";
import { isRunning, useJobs } from "@/lib/jobs";
import { JobItem } from "@/components/JobItem";
import { Section } from "./sidebar-parts";

/** Os jobs rodando, acima dos projetos (Configurações → Barra lateral). Some quando nada roda. */
export function SidebarJobs() {
  const { t } = useTranslation();
  const jobs = (useJobs().data ?? []).filter(isRunning);
  if (jobs.length === 0) return null;
  return (
    <section aria-label={t("sidebar.jobs")}>
      <Section title={t("sidebar.jobs")} stateKey="jobs" reveal={false}>
        <ul className="border-line rounded-lg border">
          {jobs.map((job) => <JobItem key={job.id} job={job} className="px-2" />)}
        </ul>
      </Section>
    </section>
  );
}
