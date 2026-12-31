import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { cx } from "@/lib/cx";
import type { Project } from "@/api";
import { ConnectionChoices, SkillChoices } from "@/components/ToolChoices";
import { useUpdateProject } from "@/lib/daemon";

const same = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Conexões e skills que toda tarefa do projeto recebe, e as sessões do terminal abertas na pasta dele. */
export function ProjectTools({ project }: { project: Project }) {
  const { t } = useTranslation();
  const saved = { connections: project.connections ?? [], skills: project.skills ?? [] };
  const key = `${saved.connections.join(",")}|${saved.skills.join(",")}`;
  const [edits, setEdits] = useState<{ key: string; connections: string[]; skills: string[] } | null>(null);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const update = useUpdateProject();
  const active = edits?.key === key ? edits : null;
  const connections = active?.connections ?? saved.connections;
  const skills = active?.skills ?? saved.skills;
  // O "salvo" de antes não vale para o que acabou de mudar.
  const edit = (next: { connections: string[]; skills: string[] }) => {
    setEdits({ key, ...next });
    setStatus(null);
  };
  const setConnections = (next: string[]) => edit({ connections: next, skills });
  const setSkills = (next: string[]) => edit({ connections, skills: next });
  const dirty = !same(connections, saved.connections) || !same(skills, saved.skills);
  const save = async () => {
    setStatus(null);
    try {
      await update.mutateAsync({ id: project.id, connections, skills });
      setStatus({ ok: true, text: t("projectTools.saved") });
    } catch (e) {
      setStatus({ ok: false, text: e instanceof Error ? e.message : t("projectTools.error") });
    }
  };
  return (
    <section aria-labelledby="pv-tools" className="flex flex-col gap-3">
      <div className="flex flex-col gap-0.5">
        <h3 id="pv-tools" className="text-sm font-medium">{t("projectTools.title")}</h3>
        <p className="text-muted-fg text-sm">{t("projectTools.hint")}</p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <ConnectionChoices selected={connections} onChange={setConnections} hint={t("projectTools.connectionsHint")} />
        <SkillChoices selected={skills} onChange={setSkills} hint={t("projectTools.skillsHint")} />
      </div>
      <div className="flex items-center gap-3">
        <Button onClick={() => void save()} disabled={update.isPending || !dirty} className="bg-primary text-primary-fg border-primary">
          {t("projectTools.save")}
        </Button>
        {status && (
          <p role={status.ok ? "status" : "alert"} className={cx("text-sm", status.ok ? "text-muted-fg" : "text-failed")}>{status.text}</p>
        )}
      </div>
    </section>
  );
}
