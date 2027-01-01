import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { Preset } from "@/api";
import { BranchPicker } from "@/components/BranchPicker";
import { EntityAvatar } from "@/components/EntityAvatar";

/** Valor do Select para "sem revisão". */
const NOW = "now";

/** Worktree própria e, com ela, o preset que revisa o diff ao concluir. */
export function IsolationFields({ isolated, canIsolate, comparing, onIsolateChange, projectId, branch, baseBranch, onBaseBranchChange, presets, reviewWith, onReviewWithChange }: {
  isolated: boolean;
  canIsolate: boolean;
  comparing: boolean;
  onIsolateChange: (value: boolean) => void;
  /** Sem ele (fora de um repositório), a branch de partida não se escolhe. */
  projectId: string | undefined;
  /** A branch aberta na pasta do projeto. */
  branch: string | null;
  baseBranch: string | null;
  onBaseBranchChange: (branch: string | null) => void;
  presets: Preset[];
  reviewWith: string | null;
  onReviewWithChange: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Field>
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-1">
            <FieldLabel>{t("delegate.isolate")}</FieldLabel>
            <FieldDescription>
              {t(canIsolate ? "delegate.isolateHint" : "delegate.isolateUnavailable")}
            </FieldDescription>
          </div>
          <Switch checked={isolated} onCheckedChange={onIsolateChange} disabled={!canIsolate || comparing}>
            <SwitchThumb />
          </Switch>
        </div>
      </Field>

      {isolated && projectId && (
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm font-medium">{t("workplace.base")}</span>
          <BranchPicker projectId={projectId} current={branch} value={baseBranch} onChange={onBaseBranchChange} />
          <p className="text-muted-fg text-xs">{t("workplace.baseHint")}</p>
        </div>
      )}

      {isolated && presets.length > 0 && (
        <Field>
          <FieldLabel>{t("delegate.reviewWith")}</FieldLabel>
          <Select
            value={reviewWith ?? NOW}
            onValueChange={(value) => onReviewWithChange(typeof value === "string" && value !== NOW ? value : null)}
            items={[{ value: NOW, label: t("delegate.reviewNone") }, ...presets.map((p) => ({ value: p.id, label: p.name }))]}
          >
            <SelectTrigger className="w-full justify-between">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NOW}>{t("delegate.reviewNone")}</SelectItem>
              {presets.map((p) => (
                <SelectItem key={p.id} value={p.id} className="gap-2">
                  <EntityAvatar avatar={p.avatar} name={p.name} size="xs" />
                  {p.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <FieldDescription>{t("delegate.reviewHint")}</FieldDescription>
        </Field>
      )}
    </>
  );
}
