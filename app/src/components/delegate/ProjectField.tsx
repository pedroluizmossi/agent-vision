import { memo } from "react";
import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { Project } from "@/api";

export const ProjectField = memo(function ProjectField({ projects, projectId, cwd, onChange, disabled }: {
  projects: Project[];
  projectId: string | null;
  cwd: string;
  onChange: (id: string | null) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{t("delegate.project")}</FieldLabel>
      <Select
        value={projectId}
        onValueChange={(value) => onChange(typeof value === "string" ? value : null)}
        items={projects.map((p) => ({ value: p.id, label: p.name }))}
        placeholder={t("delegate.chooseProject")}
        disabled={disabled}
        required
      >
        <SelectTrigger className="w-full justify-between">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {projects.map((p) => (
            <SelectItem key={p.id} value={p.id} className="flex flex-col items-start gap-0">
              <span>{p.name}</span>
              <span className="text-muted-fg font-mono text-xs">{p.path}</span>
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription className="truncate font-mono text-xs" title={cwd || undefined}>
        {cwd || t("delegate.projectHint")}
      </FieldDescription>
    </Field>
  );
});
