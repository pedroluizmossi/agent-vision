import { Fragment, useState } from "react";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { PlusIcon, SendIcon, TriangleAlertIcon } from "lucide-react";
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteEmpty,
  AutocompleteGroup,
  AutocompleteGroupLabel,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteLabel,
  AutocompleteList,
  AutocompleteSeparator,
} from "@ui-sdk/react/autocomplete";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogShortcut,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
  FieldLegend,
  FieldSet,
} from "@ui-sdk/react/field";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { isAgentKind, type AgentKind, type Autonomy, type ModelInfo, type Project } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useAgents, useModels, useProjectGit, useProjects, useSubmitTask, useTask } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import type { UserSettings } from "@/lib/user-settings";
import { AGENT_BRAND, modelBrand, providerBrand } from "@/lib/brands";
import { BrandDot } from "./StatusBadge";

const ROLES = ["implementer", "reviewer", "tester", "documenter", "researcher", "architect"] as const;
const AUTONOMY: Autonomy[] = ["read_only", "edit", "full"];

export function DelegateDialog({ disabled, defaults }: { disabled: boolean; defaults: UserSettings }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { data: agents = [] } = useAgents();
  const submitTask = useSubmitTask();
  const [open, setOpen] = useState(false);
  const [agent, setAgent] = useState(defaults.agent);
  const { data: projects = [] } = useProjects();
  const params = useParams({ strict: false });
  const current = useTask(params.taskId ?? "").data;
  const [lastProject, setLastProject] = usePersistentState<string | null>("av.lastProject", null);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [autonomy, setAutonomy] = useState<Autonomy>(defaults.autonomy);
  const [role, setRole] = useState("");
  const [model, setModel] = useState("");
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [isolate, setIsolate] = usePersistentState("av.isolate", false);

  const selected = agents.find((a) => a.kind === agent);
  const project = projects.find((p) => p.id === projectId);
  const cwd = project?.path ?? "";
  // `null` = a pasta não é um repositório; sem commits não há de onde criar a branch.
  const git = useProjectGit(open ? project?.id : undefined).data;
  const canIsolate = git === undefined || git?.head != null;
  const isolated = isolate && canIsolate;
  const models = useModels(agent, open && selected?.available === true);
  const defaultModel = models.data?.find((m) => m.default);
  const chosenModel = models.data?.find((m) => m.id === model.trim());
  const modelGroups = groupByProvider(models.data ?? []);
  const autonomyLabel = t(`delegate.autonomy.${autonomy}`);
  const ompEdit = agent === "omp" && autonomy === "edit";
  const canSubmit =
    prompt.trim() !== "" && project != null && !submitTask.isPending && selected?.available !== false;

  const submit = async () => {
    if (!canSubmit) return;
    setError(null);
    try {
      const task = await submitTask.mutateAsync({
        agent,
        prompt,
        cwd,
        role: role.trim() || null,
        model: model.trim() || null,
        autonomy,
        isolated,
      });
      setLastProject(project!.id);
      setPrompt("");
      setRole("");
      setModel("");
      setOpen(false);
      toast.success(t("delegate.submitted"), { description: task.role ?? task.prompt.slice(0, 80) });
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setAgent(defaults.agent);
        setProjectId(defaultProject(projects, params.taskId ? current?.cwd ?? null : null, lastProject));
        setAutonomy(defaults.autonomy);
        setModel("");
      }
      setOpen(next);
    }}>
      <DialogTrigger shortcut="n" disabled={disabled || projects.length === 0}
        title={projects.length === 0 ? t("delegate.noProject") : undefined} className="bg-primary text-primary-fg border-primary">
        <PlusIcon /> {t("delegate.title")} <DialogShortcut className="opacity-70" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="max-h-[calc(100dvh-2rem)] w-[min(40rem,calc(100vw-2rem))] overflow-y-auto">
        <form
          className="flex flex-col gap-5"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{t("delegate.title")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t("delegate.description")}
            </DialogDescription>
          </div>

          <FieldSet>
            <FieldLegend>{t("delegate.agent")}</FieldLegend>
            <SegmentedControl
              aria-label={t("delegate.agent")}
              value={agent}
              onValueChange={(v) => {
                if (!isAgentKind(v) || v === agent) return;
                setAgent(v);
                setModel("");
              }}
              className="w-full"
            >
              <SegmentedControlIndicator />
              {agents.map((a) => (
                <SegmentedControlItem
                  key={a.kind}
                  value={a.kind}
                  disabled={!a.available}
                  className="h-auto flex-1 flex-col gap-0 py-1.5"
                >
                  <span className="inline-flex items-center gap-1.5 font-medium">
                    <BrandDot brand={AGENT_BRAND[a.kind]} />
                    {a.label}
                  </span>
                  <span className="text-muted-fg font-mono text-xs">
                    {a.available ? a.binary : t("delegate.notInstalled")}
                  </span>
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </FieldSet>

          <div className="grid gap-4 sm:grid-cols-2">
            {/* A raiz do Autocomplete não renderiza elemento; o div imita o layout do Field. */}
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Autocomplete value={role} onValueChange={setRole} openOnFocus>
                <AutocompleteLabel>{t("delegate.role")}</AutocompleteLabel>
                <AutocompleteInput placeholder={t("delegate.roleExample")} className="w-full" />
                <AutocompleteContent>
                  <AutocompleteList>
                    {ROLES.map((id) => {
                      const suggestion = t(`delegate.role.${id}`);
                      return <AutocompleteItem key={id} value={suggestion}>{suggestion}</AutocompleteItem>;
                    })}
                  </AutocompleteList>
                </AutocompleteContent>
              </Autocomplete>
            </div>
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Autocomplete key={agent} value={model} onValueChange={setModel} openOnFocus>
                <AutocompleteLabel>{t("delegate.model")}</AutocompleteLabel>
                <AutocompleteInput
                  placeholder={defaultModel ? t("delegate.defaultModelNamed", { name: defaultModel.name }) : t("delegate.defaultModel")}
                  spellCheck={false}
                  className="w-full"
                />
                <AutocompleteContent>
                  <AutocompleteEmpty>
                    {t(models.isFetching ? "delegate.loadingModels" : models.isError
                      ? "delegate.modelCatalogError"
                      : "delegate.noModels")}
                  </AutocompleteEmpty>
                  <AutocompleteList className="max-h-56 overflow-y-auto">
                    {modelGroups.map((group, index) => (
                      <Fragment key={group.provider ?? ""}>
                        {index > 0 && <AutocompleteSeparator />}
                        <AutocompleteGroup>
                          {group.provider && (
                            <AutocompleteGroupLabel
                              data-brand={providerBrand(group.provider)}
                              className="text-brand flex items-center gap-1.5 text-xs font-semibold"
                            >
                              <BrandDot brand={providerBrand(group.provider)} />
                              {group.provider}
                            </AutocompleteGroupLabel>
                          )}
                          {group.models.map((m) => (
                            <ModelSuggestion key={m.id} agent={agent} model={m} />
                          ))}
                        </AutocompleteGroup>
                      </Fragment>
                    ))}
                  </AutocompleteList>
                </AutocompleteContent>
              </Autocomplete>
              {chosenModel && chosenModel.name !== chosenModel.id && (
                <p className="text-muted-fg truncate text-xs" title={chosenModel.description ?? undefined}>{chosenModel.name}</p>
              )}
            </div>
          </div>

          <Field>
            <FieldLabel>{t("delegate.project")}</FieldLabel>
            <Select
              value={projectId}
              onValueChange={(value) => setProjectId(typeof value === "string" ? value : null)}
              items={projects.map((p) => ({ value: p.id, label: p.name }))}
              placeholder={t("delegate.chooseProject")}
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
            <FieldDescription className="font-mono text-xs">{cwd || t("delegate.projectHint")}</FieldDescription>
          </Field>

          <Field>
            <div className="flex items-start justify-between gap-4">
              <div className="flex min-w-0 flex-col gap-1">
                <FieldLabel>{t("delegate.isolate")}</FieldLabel>
                <FieldDescription>
                  {t(canIsolate ? "delegate.isolateHint" : "delegate.isolateUnavailable")}
                </FieldDescription>
              </div>
              <Switch checked={isolated} onCheckedChange={setIsolate} disabled={!canIsolate}>
                <SwitchThumb />
              </Switch>
            </div>
          </Field>

          <FieldSet>
            <FieldLegend>{t("delegate.autonomy")}</FieldLegend>
            <SegmentedControl
              aria-label={t("delegate.autonomy")}
              value={autonomy}
              onValueChange={(v) => v && setAutonomy(v as Autonomy)}
              className="w-full"
            >
              <SegmentedControlIndicator />
              {AUTONOMY.map((id) => (
                <SegmentedControlItem key={id} value={id} className="flex-1">
                  {t(`delegate.autonomy.${id}`)}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
            <FieldDescription
              className={autonomy === "full" || ompEdit ? "text-cancelled flex items-center gap-1.5" : undefined}
            >
              {(autonomy === "full" || ompEdit) && <TriangleAlertIcon className="size-3.5" />}
              {t(ompEdit ? "delegate.ompEditHint" : `delegate.autonomyHint.${autonomy}`)}
            </FieldDescription>
          </FieldSet>

          <Field invalid={error != null}>
            <FieldLabel>{t("delegate.instructions")}</FieldLabel>
            <Textarea
              autoFocus
              rows={6}
              value={prompt}
              onValueChange={setPrompt}
              submitShortcut="mod+enter"
              required
              placeholder={t("delegate.instructionsPlaceholder")}
              className="min-h-32"
            />
            {error !== null ? (
              <FieldError match>
                {error ? t("projects.errorWithDetail", { message: t("delegate.submitError"), detail: error }) : t("delegate.submitError")}
              </FieldError>
            ) : (
              <FieldDescription>{t("delegate.submitShortcut")}</FieldDescription>
            )}
          </Field>

          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button
              type="submit"
              disabled={!canSubmit}
              className="bg-primary text-primary-fg border-primary"
              data-agent-confirm={t(ompEdit ? "delegate.confirmUnsandboxedWrites" : "delegate.confirm", {
                agent: selected?.label ?? t("delegate.defaultAgent"),
                path: cwd,
                autonomy: autonomyLabel,
              })}
            >
              <SendIcon /> {t(submitTask.isPending ? "delegate.submitting" : "delegate.submit")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function defaultProject(projects: Project[], taskCwd: string | null, last: string | null): string | null {
  return (
    projectOf(taskCwd, projects)?.id ??
    projects.find((p) => p.id === last)?.id ??
    projects[0]?.id ??
    null
  );
}

/** Uma sugestão de modelo: nome, id e descrição. O provedor já aparece no título do grupo. */
function ModelSuggestion({ agent, model: m }: { agent: AgentKind; model: ModelInfo }) {
  const { t } = useTranslation();
  return (
    <AutocompleteItem
      value={m.id}
      label={m.id}
      keywords={[m.name, m.provider ?? "", m.description ?? ""]}
      aria-label={m.name === m.id ? m.id : `${m.name} (${m.id})`}
      className="flex flex-col items-start gap-0.5"
    >
      <span className="flex w-full items-center gap-2">
        <BrandDot brand={modelBrand(agent, m.id, m.provider)} />
        <span className="min-w-0 truncate font-medium">{m.name}</span>
        {m.default && <span className="text-muted-fg shrink-0 text-xs">{t("delegate.defaultBadge")}</span>}
      </span>
      {m.name !== m.id && <span className="text-muted-fg font-mono text-xs break-all">{m.id}</span>}
      {m.description && <span className="text-muted-fg text-xs">{m.description}</span>}
    </AutocompleteItem>
  );
}

/** Agrupa por provedor, na ordem em que a CLI listou; sem provedor vira um grupo só, sem título. */
function groupByProvider(models: ModelInfo[]) {
  const groups = new Map<string | null, ModelInfo[]>();
  for (const m of models) {
    const list = groups.get(m.provider) ?? [];
    list.push(m);
    groups.set(m.provider, list);
  }
  return [...groups].map(([provider, list]) => ({ provider, models: list }));
}
