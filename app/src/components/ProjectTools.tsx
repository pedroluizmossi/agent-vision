import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { Project } from "@/api";
import { ConnectionChoices, SkillChoices } from "@/components/ToolChoices";
import { useUpdateProject } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const saveAction = defineControl("projectTools.save", "projectTools.save");


const same = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Conexões e skills que toda tarefa do projeto recebe, e as sessões do terminal abertas na pasta dele. */
export function ProjectTools({ project }: { project: Project }) {
  const { t } = useTranslation();
  const saved = { connections: project.connections ?? [], skills: project.skills ?? [] };
  const [connections, setConnections] = useState(saved.connections);
  const [skills, setSkills] = useState(saved.skills);
  const [status, setStatus] = useState<string | null>(null);
  const update = useUpdateProject();
  const key = `${saved.connections.join(",")}|${saved.skills.join(",")}`;
  useEffect(() => {
    setConnections(saved.connections);
    setSkills(saved.skills);
    // A chave resume as duas listas salvas.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  const dirty = !same(connections, saved.connections) || !same(skills, saved.skills);
  const save = async () => {
    setStatus(null);
    try {
      await update.mutateAsync({ id: project.id, connections, skills });
      setStatus(t("projectTools.saved"));
    } catch (e) {
      setStatus(e instanceof Error ? e.message : t("projectTools.error"));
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
        <Button {...saveAction.button(() => void save(), { disabled: update.isPending || !dirty })} className="bg-primary text-primary-fg border-primary">
          {t("projectTools.save")}
        </Button>
        {status && <p role="status" className="text-muted-fg text-sm">{status}</p>}
      </div>
    </section>
  );
}
