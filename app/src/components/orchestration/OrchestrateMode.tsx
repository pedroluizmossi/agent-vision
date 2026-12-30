import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import type { OrchestrationProfile } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { workflowKeys } from "@/lib/daemon/workflows";
import { isRecipe, type Recipe, RECIPES, recipeFile } from "@/lib/recipes";
import { validateRootSearch } from "@/router-search";

/** A conversa que coordena, com o perfil Padrão. */
export const CHIEF = "chief";
const PROFILE = "profile:";

/** O perfil que a conversa usa no modo escolhido: um da pessoa ou o Padrão. */
export const profileOf = (mode: string, profiles: readonly OrchestrationProfile[]) =>
  profiles.find((p) => `${PROFILE}${p.id}` === mode) ?? profiles.find((p) => p.id === "standard") ?? profiles[0];

/** O modo guardado que ainda existe: um perfil apagado volta para a conversa. */
export function knownMode(saved: string | null, legacy: string, profiles: readonly OrchestrationProfile[]): string {
  const mine = profiles.filter((p) => !p.builtin).map((p) => PROFILE + p.id);
  const mode = saved ?? PROFILE + legacy;
  return isRecipe(mode) || mine.includes(mode) ? mode : CHIEF;
}

/** Como orquestrar: uma receita, que o app segue passo a passo, ou uma conversa que coordena e muda de rumo com você. */
export function OrchestrateMode({ mode, profiles, onChange }: { mode: string; profiles: readonly OrchestrationProfile[]; onChange: (mode: string) => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const mine = profiles.filter((p) => !p.builtin);
  const chip = (value: string, label: string, title?: string) => (
    <PlainButton key={value} aria-pressed={mode === value} onClick={() => onChange(value)} title={title}
      className={cx("rounded-pill cursor-pointer border px-2.5 py-0.5 text-xs font-medium transition-colors",
        mode === value ? "bg-primary text-primary-fg border-primary" : "border-line bg-muted/40 text-muted-fg hover:text-fg")}>
      {label}
    </PlainButton>
  );
  const open = async (recipe: Recipe) => {
    setError(null);
    try {
      const { name } = await recipeFile(recipe);
      void qc.invalidateQueries({ queryKey: workflowKeys.list });
      void navigate({ to: "/workflows/$name", params: { name }, search: (s) => validateRootSearch(s) });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="border-line flex flex-col gap-2 border-t pt-2.5 text-xs">
      <div role="group" aria-label={t("orch.recipe.group")} className="flex flex-wrap items-center gap-1.5">
        <span className="text-muted-fg me-1 min-w-16 font-medium">{t("orch.recipe.label")}</span>
        {RECIPES.map((recipe) => chip(recipe, t(`orch.recipe.${recipe}`), t(`orch.recipe.${recipe}.hint`)))}
      </div>
      <div role="group" aria-label={t("orch.chief.group")} className="flex flex-wrap items-center gap-1.5">
        <span className="text-muted-fg me-1 min-w-16 font-medium">{t("orch.chief.label")}</span>
        {chip(CHIEF, t("orch.chief"), t("orch.chief.hint"))}
        {mine.map((p) => chip(PROFILE + p.id, p.name, p.description || p.name))}
      </div>
      <p className="text-muted-fg">
        {t(isRecipe(mode) ? `orch.recipe.${mode}.hint` : "orch.chief.hint")}{" "}
        {isRecipe(mode) && <PlainButton className="text-primary cursor-pointer hover:underline" onClick={() => void open(mode)}>{t("orch.recipe.open")}</PlainButton>}
      </p>
      {error && <p role="alert" className="text-failed">{error}</p>}
    </div>
  );
}
