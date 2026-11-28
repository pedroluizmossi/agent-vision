import { useTranslation } from "react-i18next";
import { Toggle } from "@ui-sdk/react/toggle";
import type { Preset, Project } from "@/api";
import { Section } from "@/components/delegate/Section";
import { everywhereConnections, everywhereSkills, resolveLayers, useConnections, useSkills } from "@/lib/connections";
import { cx } from "@/lib/cx";

export interface ToolsChoice {
  connections: string[] | null;
  skills: string[] | null;
}

/**
 * Conexões e skills que a tarefa vai receber: o que as camadas dão (toda tarefa, projeto, preset) já vem
 * pressionado; ligar ou desligar um chip vale só para esta tarefa.
 */
export function ToolsSection({ open, project, preset, value, onChange }: {
  open: boolean;
  project: Project | undefined;
  preset: Preset | undefined;
  value: ToolsChoice;
  onChange: (next: ToolsChoice) => void;
}) {
  const { t } = useTranslation();
  const connections = useConnections(open).data ?? [];
  const skills = useSkills(open).data ?? [];
  if (connections.length === 0 && skills.length === 0) return null;

  const layered = {
    connections: resolveLayers(everywhereConnections(connections), project?.connections ?? [], preset?.connections ?? [], connections.map((c) => c.name)),
    skills: resolveLayers(everywhereSkills(skills), project?.skills ?? [], preset?.skills ?? [], skills.map((s) => s.name)),
  };
  const current = { connections: value.connections ?? layered.connections, skills: value.skills ?? layered.skills };
  const flip = (kind: "connections" | "skills", name: string, on: boolean) => {
    const list = current[kind];
    onChange({ ...value, [kind]: on ? [...list.filter((n) => n !== name), name] : list.filter((n) => n !== name) });
  };
  const chip = "rounded-pill border-line text-muted-fg border px-2.5 py-0.5 font-mono text-xs data-pressed:border-primary data-pressed:bg-primary/10 data-pressed:text-fg";

  return (
    <Section title={t("delegate.tools")}>
      <p className="text-muted-fg text-xs">{t("delegate.toolsHint")}</p>
      {connections.length > 0 && (
        <div role="group" aria-label={t("delegate.toolsConnections")} className="flex flex-wrap gap-1.5">
          {connections.map((c) => (
            <Toggle
              key={c.name}
              pressed={current.connections.includes(c.name)}
              onPressedChange={(on) => flip("connections", c.name, on)}
              title={c.description || undefined}
              className={cx(chip, !c.enabled && "line-through")}
            >
              {c.name}
            </Toggle>
          ))}
        </div>
      )}
      {skills.length > 0 && (
        <div role="group" aria-label={t("delegate.toolsSkills")} className="flex flex-wrap gap-1.5">
          {skills.map((s) => (
            <Toggle
              key={s.name}
              pressed={current.skills.includes(s.name)}
              onPressedChange={(on) => flip("skills", s.name, on)}
              title={s.description || undefined}
              className={chip}
            >
              {s.name}
            </Toggle>
          ))}
        </div>
      )}
    </Section>
  );
}
