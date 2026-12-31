import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { CheckIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { api, type Job, type Project } from "@/api";
import { JobStatusLine } from "@/components/JobStatusLine";
import { useSystem } from "@/lib/daemon";
import { isRunning, trackStartedJob, useJobs, waitForJob } from "@/lib/jobs";
import { clonedProjectId } from "@/lib/project-clone";

/**
 * O cadastro de um projeto pelo endereço do Git (ADR 0047). O clone é um job: fechar o diálogo não o
 * interrompe, e o fim dele avisa como o de qualquer job.
 */
export function CloneProjectForm({ onAdded, actions, autoFocus }: {
  onAdded?: (project: Project) => void;
  /** Botões antes do Clonar (o Cancelar do diálogo). */
  actions?: ReactNode;
  autoFocus?: boolean;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const projectsDir = useSystem(true).data?.projects_dir;
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [branch, setBranch] = useState("");
  const [into, setInto] = useState("");
  const [recent, setRecent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [started, setStarted] = useState<Job | null>(null);
  const jobs = useJobs().data;
  const job = started ? jobs?.find((item) => item.id === started.id) ?? started : undefined;
  // Desde o clique: até o job nascer, um segundo clique pediria outro clone.
  const [asking, setAsking] = useState(false);
  const cloning = asking || (!!job && isRunning(job));
  // O fim de um clone cujo diálogo já fechou não mexe em outro que a pessoa abriu depois.
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => { shown.current = false; };
  }, []);

  const clone = async () => {
    setError(null);
    setAsking(true);
    try {
      const job = await api.cloneProject({ url, name, branch, into, recent });
      trackStartedJob(qc, job);
      setStarted(job);
      const id = clonedProjectId(await waitForJob(qc, job.id));
      const project = (await api.projects()).find((item) => item.id === id);
      if (project && shown.current) onAdded?.(project);
    } catch (e) {
      // Um job que o daemon perdeu continuaria "clonando" aqui, com o formulário preso.
      setStarted(null);
      setError(e instanceof Error ? e.message : "");
    } finally {
      setAsking(false);
    }
  };

  return (
    <form className="flex flex-col gap-5" onSubmit={(e) => {
      e.preventDefault();
      void clone();
    }}>
      <Field invalid={error !== null}>
        <FieldLabel>{t("projects.clone.url")}</FieldLabel>
        <Input autoFocus={autoFocus} value={url} onValueChange={setUrl} disabled={cloning} spellCheck={false}
          placeholder="https://github.com/acme/app.git" className="font-mono text-xs" />
        {error !== null
          ? <FieldError match>{error ? t("projects.errorWithDetail", { message: t("projects.clone.error"), detail: error }) : t("projects.clone.error")}</FieldError>
          : <FieldDescription>{t("projects.clone.urlHint")}</FieldDescription>}
      </Field>
      <div className="grid gap-5 sm:grid-cols-2">
        <Field>
          <FieldLabel>{t("projects.clone.name")}</FieldLabel>
          <Input value={name} onValueChange={setName} disabled={cloning} spellCheck={false}
            placeholder={t("projects.clone.nameDefault")} className="font-mono text-xs" />
        </Field>
        <Field>
          <FieldLabel>{t("projects.clone.branch")}</FieldLabel>
          <Input value={branch} onValueChange={setBranch} disabled={cloning} spellCheck={false}
            placeholder={t("projects.clone.branchDefault")} className="font-mono text-xs" />
        </Field>
      </div>
      <Field>
        <FieldLabel>{t("projects.clone.into")}</FieldLabel>
        <Input value={into} onValueChange={setInto} disabled={cloning} spellCheck={false}
          placeholder={projectsDir ?? "~/projects"} className="font-mono text-xs" />
        <FieldDescription>{t("projects.clone.intoHint")}</FieldDescription>
      </Field>
      <label data-slot="label" className="flex items-start gap-2 text-sm">
        <Checkbox className="mt-0.5" checked={recent} onCheckedChange={(value) => setRecent(value === true)} disabled={cloning}>
          <CheckboxIndicator><CheckIcon aria-hidden="true" /></CheckboxIndicator>
        </Checkbox>
        <span className="flex min-w-0 flex-col">
          <span>{t("projects.clone.recent")}</span>
          <span className="text-muted-fg text-xs">{t("projects.clone.recentHint")}</span>
        </span>
      </label>
      {cloning && job && <JobStatusLine job={job} text={t("projects.clone.running")} />}
      <div className="flex justify-end gap-2">
        {actions}
        <Button type="submit" disabled={!url.trim() || cloning} className="bg-primary text-primary-fg border-primary">
          {t("projects.clone.submit")}
        </Button>
      </div>
    </form>
  );
}
