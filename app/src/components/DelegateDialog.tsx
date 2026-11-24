import { useState } from "react";
import { useNavigate, useParams } from "@tanstack/react-router";
import { PlusIcon, SendIcon, TriangleAlertIcon } from "lucide-react";
import {
  Autocomplete,
  AutocompleteContent,
  AutocompleteEmpty,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteLabel,
  AutocompleteList,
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
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { isAgentKind, type Autonomy, type Project } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useAgents, useModels, useProjects, useSubmitTask, useTask } from "@/lib/daemon";
import { projectOf } from "@/lib/projects";
import type { UserSettings } from "@/lib/user-settings";

const ROLES = ["implementador", "revisor", "testador", "documentador", "pesquisador", "arquiteto"];

const AUTONOMY: { id: Autonomy; label: string; hint: string }[] = [
  { id: "read_only", label: "Somente leitura", hint: "Analisa e planeja, sem alterar arquivos." },
  { id: "edit", label: "Pode editar", hint: "Edita arquivos dentro do diretório de trabalho." },
  { id: "full", label: "Total", hint: "Sem sandbox nem aprovações. Use com cuidado." },
];

export function DelegateDialog({ disabled, defaults }: { disabled: boolean; defaults: UserSettings }) {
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

  const selected = agents.find((a) => a.kind === agent);
  const project = projects.find((p) => p.id === projectId);
  const cwd = project?.path ?? "";
  const models = useModels(agent, open && selected?.available === true);
  const autonomyOption = AUTONOMY.find((option) => option.id === autonomy)!;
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
      });
      setLastProject(project!.id);
      setPrompt("");
      setRole("");
      setModel("");
      setOpen(false);
      toast.success("Tarefa delegada", { description: task.role ?? task.prompt.slice(0, 80) });
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError((e as Error).message);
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
        title={projects.length === 0 ? "Adicione um projeto antes de delegar" : undefined} className="bg-primary text-primary-fg border-primary">
        <PlusIcon /> Delegar tarefa <DialogShortcut className="opacity-70" />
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
            <DialogTitle className="text-lg font-semibold">Delegar tarefa</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              Escolha o agent, a função e o que ele deve fazer. Depois é só acompanhar e continuar a
              conversa.
            </DialogDescription>
          </div>

          <FieldSet>
            <FieldLegend>Agent</FieldLegend>
            <SegmentedControl
              aria-label="Agent"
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
                  <span className="font-medium">{a.label}</span>
                  <span className="text-muted-fg font-mono text-xs">
                    {a.available ? a.binary : "não instalado"}
                  </span>
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </FieldSet>

          <div className="grid gap-4 sm:grid-cols-2">
            {/* A raiz do Autocomplete não renderiza elemento; o div imita o layout do Field. */}
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Autocomplete value={role} onValueChange={setRole} openOnFocus>
                <AutocompleteLabel>Função</AutocompleteLabel>
                <AutocompleteInput placeholder="ex.: revisor" className="w-full" />
                <AutocompleteContent>
                  <AutocompleteList>
                    {ROLES.map((r) => (
                      <AutocompleteItem key={r} value={r}>
                        {r}
                      </AutocompleteItem>
                    ))}
                  </AutocompleteList>
                </AutocompleteContent>
              </Autocomplete>
            </div>
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Autocomplete key={agent} value={model} onValueChange={setModel} openOnFocus>
                <AutocompleteLabel>Modelo</AutocompleteLabel>
                <AutocompleteInput placeholder="Padrão do agent" spellCheck={false} className="w-full" />
                <AutocompleteContent>
                  <AutocompleteEmpty>
                    {models.isFetching ? "Carregando modelos…" : models.isError
                      ? "Catálogo indisponível. Digite um modelo ou deixe em branco."
                      : "Nenhum modelo encontrado."}
                  </AutocompleteEmpty>
                  <AutocompleteList className="max-h-56 overflow-y-auto">
                    {models.data?.map((id) => (
                      <AutocompleteItem key={id} value={id} className="break-all">
                        {id}
                      </AutocompleteItem>
                    ))}
                  </AutocompleteList>
                </AutocompleteContent>
              </Autocomplete>
            </div>
          </div>

          <Field>
            <FieldLabel>Projeto</FieldLabel>
            <Select
              value={projectId}
              onValueChange={(value) => setProjectId(typeof value === "string" ? value : null)}
              items={projects.map((p) => ({ value: p.id, label: p.name }))}
              placeholder="Escolha um projeto"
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
            <FieldDescription className="font-mono text-xs">{cwd || "O agent trabalha na pasta do projeto."}</FieldDescription>
          </Field>

          <FieldSet>
            <FieldLegend>Autonomia</FieldLegend>
            <SegmentedControl
              aria-label="Autonomia"
              value={autonomy}
              onValueChange={(v) => v && setAutonomy(v as Autonomy)}
              className="w-full"
            >
              <SegmentedControlIndicator />
              {AUTONOMY.map((a) => (
                <SegmentedControlItem key={a.id} value={a.id} className="flex-1">
                  {a.label}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
            <FieldDescription
              className={autonomy === "full" || ompEdit ? "text-cancelled flex items-center gap-1.5" : undefined}
            >
              {(autonomy === "full" || ompEdit) && <TriangleAlertIcon className="size-3.5" />}
              {ompEdit ? "No Oh My Pi, escrita sem sandbox; execução exige aprovação." : autonomyOption.hint}
            </FieldDescription>
          </FieldSet>

          <Field invalid={error != null}>
            <FieldLabel>Instruções</FieldLabel>
            <Textarea
              autoFocus
              rows={6}
              value={prompt}
              onValueChange={setPrompt}
              submitShortcut="mod+enter"
              required
              placeholder="O que esse agent deve fazer?"
              className="min-h-32"
            />
            {error ? (
              <FieldError match>{error}</FieldError>
            ) : (
              <FieldDescription>Ctrl+Enter envia.</FieldDescription>
            )}
          </Field>

          <div className="flex justify-end gap-2">
            <DialogClose>Cancelar</DialogClose>
            <Button
              type="submit"
              disabled={!canSubmit}
              className="bg-primary text-primary-fg border-primary"
              data-agent-confirm={`Inicia o ${selected?.label ?? "agent"} em ${cwd} com autonomia "${autonomyOption.label}"${ompEdit ? " e escrita sem sandbox" : ""}`}
            >
              <SendIcon /> {submitTask.isPending ? "Delegando…" : "Delegar"}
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
