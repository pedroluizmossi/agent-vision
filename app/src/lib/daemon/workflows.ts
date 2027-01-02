// Workflows: a biblioteca e as execuções. O daemon avisa pelo barramento quando um arquivo ou uma execução muda
// (`realtime.ts` relê o que mudou), então nada aqui consulta de tempos em tempos.
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type StepRemote, type Task, type WorkflowDecision, type WorkflowRunDetail, type WorkflowRunQuery } from "@/api";
import { REVIEW_META } from "@/lib/task-name";
import { WORKFLOWS_KEY, WORKFLOW_RUNS_KEY, WORKFLOW_RUN_META, WORKFLOW_STEP_META } from "@/lib/workflows";

export const workflowKeys = {
  list: [...WORKFLOWS_KEY, "list"] as const,
  text: (name: string) => [...WORKFLOWS_KEY, "text", name] as const,
  templates: (language: string) => [...WORKFLOWS_KEY, "templates", language] as const,
  /** Fora de `WORKFLOWS_KEY`: gravar um arquivo não pergunta de novo aos plugins nem confere de novo um texto. */
  tools: ["workflow-tools"] as const,
  check: (name: string, source: string) => ["workflow-check", name, source] as const,
  allRuns: [...WORKFLOW_RUNS_KEY, "list"] as const,
  runs: (query: WorkflowRunQuery) => [...WORKFLOW_RUNS_KEY, "list", query] as const,
  run: (id: string) => [...WORKFLOW_RUNS_KEY, "run", id] as const,
};

export const useWorkflows = (enabled = true) => useQuery({ queryKey: workflowKeys.list, queryFn: () => api.workflows(), enabled });

export const useWorkflowText = (name: string) =>
  useQuery({ queryKey: workflowKeys.text(name), queryFn: () => api.workflow(name), retry: false });

export const useWorkflowTemplates = (language: "pt" | "en", enabled = true) =>
  useQuery({ queryKey: workflowKeys.templates(language), queryFn: () => api.workflowTemplates(language), enabled });

/** As ferramentas dos plugins ligados; só com um passo de plugin à vista, porque sobe os plugins parados. */
export const useWorkflowTools = (enabled: boolean) =>
  useQuery({ queryKey: workflowKeys.tools, queryFn: () => api.workflowTools(), enabled, retry: false, staleTime: 60_000 });

/** Os problemas do texto em edição; mostra os de antes enquanto os novos chegam. */
export const useWorkflowCheck = (name: string, source: string) =>
  useQuery({
    queryKey: workflowKeys.check(name, source),
    queryFn: () => api.checkWorkflow(name, source),
    retry: false,
    gcTime: 60_000,
    placeholderData: keepPreviousData,
  });

export const useWorkflowRuns = (query: WorkflowRunQuery = {}, enabled = true) =>
  useQuery({ queryKey: workflowKeys.runs(query), queryFn: () => api.workflowRuns(query), enabled });

export const useWorkflowRun = (id: string) =>
  useQuery({ queryKey: workflowKeys.run(id), queryFn: () => api.workflowRun(id), retry: false });

/**
 * A parte de outra máquina no passo de que a tarefa é, se ela só guarda o trabalho feito lá: nasce sem sessão, e não se conversa com ela
 * (ADR 0130). `undefined`: a execução ainda não respondeu. `null`: é uma tarefa como as outras, ou a de quem revisa.
 */
export function useKeptWork(task: Pick<Task, "meta" | "session_id">): StepRemote | null | undefined {
  const run = task.meta?.[WORKFLOW_RUN_META];
  const mayKeep = !!run && !task.session_id && !task.meta?.[REVIEW_META];
  const { data, isPending } = useQuery({ queryKey: workflowKeys.run(run ?? ""), queryFn: () => api.workflowRun(run!), retry: false, enabled: mayKeep });
  if (!mayKeep) return null;
  if (isPending) return undefined;
  return data?.steps.find((step) => step.step === task.meta?.[WORKFLOW_STEP_META])?.remote ?? null;
}

export function useCreateWorkflow() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, source }: { name: string; source: string }) => api.createWorkflow(name, source),
    onSuccess: (text) => {
      qc.setQueryData(workflowKeys.text(text.name), text);
      void qc.invalidateQueries({ queryKey: workflowKeys.list });
    },
  });
}

export function useSaveWorkflow() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, source, base }: { name: string; source: string; base?: string }) => api.saveWorkflow(name, source, base),
    onSuccess: (text) => {
      qc.setQueryData(workflowKeys.text(text.name), text);
      void qc.invalidateQueries({ queryKey: workflowKeys.list });
    },
  });
}

export function useDeleteWorkflow() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => api.deleteWorkflow(name),
    onSuccess: (_, name) => {
      qc.removeQueries({ queryKey: workflowKeys.text(name) });
      void qc.invalidateQueries({ queryKey: workflowKeys.list });
    },
  });
}

/** Depois de um pedido sobre execuções, dê certo ou não, elas são relidas. */
function useRunMutation<Input, Output>(mutationFn: (input: Input) => Promise<Output>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn, onSettled: () => void qc.invalidateQueries({ queryKey: WORKFLOW_RUNS_KEY }) });
}

export const useRunWorkflow = () =>
  useRunMutation(({ name, project, inputs, attachments }: { name: string; project: string; inputs: Record<string, string>; attachments?: string[] }) =>
    api.runWorkflow(name, project, inputs, attachments));

export const useCancelWorkflowRun = () => useRunMutation((id: string) => api.cancelWorkflowRun(id));

export const useResumeWorkflowRun = () => useRunMutation((id: string) => api.resumeWorkflowRun(id));

export function useAnswerWorkflow(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ step, decision, comment, edited }: { step: string; decision: WorkflowDecision; comment?: string; edited?: unknown }) =>
      api.answerWorkflow(id, step, decision, comment, edited),
    onSuccess: (detail: WorkflowRunDetail) => qc.setQueryData(workflowKeys.run(id), detail),
    onSettled: () => void qc.invalidateQueries({ queryKey: WORKFLOW_RUNS_KEY }),
  });
}
