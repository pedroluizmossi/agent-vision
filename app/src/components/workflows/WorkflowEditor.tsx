import { Suspense, lazy, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useBlocker, useNavigate } from "@tanstack/react-router";
import { ArrowLeftIcon, BlocksIcon, BotIcon, MergeIcon, PlayIcon, PlusIcon, SaveIcon, UserCheckIcon, type LucideIcon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { ApiError, type WorkflowDiagnostic, type WorkflowText } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { RunWorkflowDialog } from "@/components/workflows/RunWorkflowDialog";
import { StepInspector, type Edit } from "@/components/workflows/StepInspector";
import { WorkflowCanvas } from "@/components/workflows/WorkflowCanvas";
import { WorkflowSettings } from "@/components/workflows/WorkflowSettings";
import { WorkflowProblems } from "@/components/workflows/WorkflowStatus";
import { useActionHandler } from "@/lib/actions";
import { useSaveWorkflow, useWorkflowCheck, useWorkflows, useWorkflowText } from "@/lib/daemon/workflows";
import { addStep, freeId, readWorkflow, stepOfPath, type StepDoc } from "@/lib/workflow-doc";
import { validateRootSearch } from "@/router-search";

// O Monaco só carrega com a aba YAML aberta.
const CodeEditor = lazy(() => import("@/components/CodeEditor").then((m) => ({ default: m.CodeEditor })));

type View = "draw" | "yaml";

/** `#/workflows/<nome>`: o editor de um workflow, no desenho ou no YAML. Os dois mexem no mesmo texto. */
export function WorkflowEditor({ name }: { name: string }) {
  const { t } = useTranslation();
  const text = useWorkflowText(name);
  if (text.data) return <Editor key={name} text={text.data} onReload={async () => (await text.refetch()).data} />;
  return (
    <section className="flex flex-col items-start gap-3 px-4 py-6 md:px-8">
      {text.isError
        ? <p role="alert" className="text-failed text-sm">{text.error.message}</p>
        : <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workflows.loading")}</p>}
      <Button className="no-underline" render={<Link to="/workflows" search={(s) => validateRootSearch(s)} />}>
        <ArrowLeftIcon aria-hidden className="size-4" /> {t("workflows.back")}
      </Button>
    </section>
  );
}

/** O texto com meio segundo de sossego: conferir a cada tecla seria um pedido por letra. */
function useSettled(value: string): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), 400);
    return () => clearTimeout(timer);
  }, [value]);
  return settled;
}

function Editor({ text, onReload }: { text: WorkflowText; onReload: () => Promise<WorkflowText | undefined> }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const save = useSaveWorkflow();
  const info = useWorkflows().data?.find((w) => w.name === text.name);
  // O texto gravado de que o rascunho partiu: o `hash` dele volta ao gravar, para não apagar o que outro gravou no meio.
  const [saved, setSaved] = useState(text);
  const [source, setSource] = useState(text.source);
  const [view, setView] = useState<View>("draw");
  const [selected, setSelected] = useState<number | null>(null);
  const [goto, setGoto] = useState<{ line: number; at: number }>();
  const [running, setRunning] = useState(false);
  const [reloading, setReloading] = useState(false);
  const dirty = source !== saved.source;
  if (text.hash !== saved.hash && !dirty) {
    setSaved(text);
    setSource(text.source);
  }
  const doc = useMemo(() => readWorkflow(source), [source]);
  const check = useWorkflowCheck(text.name, useSettled(source));
  const problems = check.data ?? text.diagnostics;
  const broken = problems.some((p) => p.severity === "error");
  const step = selected === null ? undefined : doc.steps[selected];
  const conflict = save.error instanceof ApiError && save.error.code === "conflict";
  const edit = (change: Edit) => setSource(change);

  const store = (over = false) => {
    if ((!dirty && !over) || save.isPending) return;
    save.mutate({ name: text.name, source, base: over ? undefined : saved.hash }, {
      onSuccess: (next) => {
        setSaved(next);
        toast.success(t("workflows.editor.saved"));
      },
    });
  };
  const reload = async () => {
    if (reloading) return;
    setReloading(true);
    try {
      const fresh = (await onReload()) ?? text;
      setSaved(fresh);
      setSource(fresh.source);
      save.reset();
    } finally {
      setReloading(false);
    }
  };
  useActionHandler("workflows.save", () => store(), () => dirty);
  const leaving = useBlocker({ shouldBlockFn: () => dirty, enableBeforeUnload: () => dirty, withResolver: true });

  const reveal = (line: number) => {
    setView("yaml");
    setGoto({ line, at: Date.now() });
  };
  const openProblem = (problem: WorkflowDiagnostic) => {
    const index = stepOfPath(problem.path);
    if (view === "draw" && index !== undefined && doc.steps[index]) setSelected(index);
    else if (view === "draw" && !doc.broken && problem.line === 0) setSelected(null);
    else reveal(Math.max(1, problem.line));
  };
  const title = doc.title || text.name;

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <header className="border-line flex shrink-0 flex-wrap items-center gap-2 border-b px-4 py-3">
        <Button aria-label={t("workflows.back")} title={t("workflows.back")} render={<Link to="/workflows" search={(s) => validateRootSearch(s)} />}>
          <ArrowLeftIcon aria-hidden className="size-4" />
        </Button>
        <div className="min-w-0 flex-1">
          <h1 className="truncate text-base font-semibold">{title}</h1>
          <p className="text-muted-fg truncate text-xs">
            {text.name}.yaml · {t(dirty ? "workflows.editor.unsaved" : "workflows.editor.allSaved")}
          </p>
        </div>
        <SegmentedControl aria-label={t("workflows.editor.view")} value={view} onValueChange={(next) => (next === "draw" || next === "yaml") && setView(next)}>
          <SegmentedControlIndicator />
          <SegmentedControlItem value="draw">{t("workflows.editor.draw")}</SegmentedControlItem>
          <SegmentedControlItem value="yaml">YAML</SegmentedControlItem>
        </SegmentedControl>
        <AddStep steps={doc.steps} after={selected ?? undefined} disabled={doc.broken}
          onAdd={(fields) => {
            edit((current) => addStep(current, fields, selected ?? undefined));
            setSelected(selected === null ? doc.steps.length : selected + 1);
          }} />
        <Button disabled={dirty || broken || !info} title={dirty ? t("workflows.editor.saveFirst") : undefined} onClick={() => setRunning(true)}>
          <PlayIcon aria-hidden className="size-4" /> {t("workflows.run")}
        </Button>
        <Button className={PRIMARY} disabled={!dirty || save.isPending} onClick={() => store()}>
          <SaveIcon aria-hidden className="size-4" /> {t("workflows.editor.save")}
        </Button>
      </header>
      {save.isError && (
        <div role="alert" className="bg-failed/10 border-line flex flex-wrap items-center gap-2 border-b px-4 py-2 text-sm">
          <span className="min-w-0 flex-1">{conflict ? t("workflows.editor.conflict") : save.error.message}</span>
          {conflict && (
            <>
              <Button disabled={reloading} onClick={() => void reload()}>{t("workflows.editor.reload")}</Button>
              <Button className="text-failed" onClick={() => store(true)}>{t("workflows.editor.overwrite")}</Button>
            </>
          )}
        </div>
      )}
      <div className="flex min-h-0 flex-1 flex-col lg:flex-row">
        <div className="flex min-h-72 min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1">
            {view === "yaml" ? (
              <Suspense fallback={<p role="status" className="av-shimmer text-muted-fg p-4 text-sm">{t("workflows.loading")}</p>}>
                <CodeEditor uri={`workflow://${text.name}.yaml`} label={t("workflows.editor.yamlOf", { name: title })} value={source} goto={goto} markers={problems} onChange={setSource} />
              </Suspense>
            ) : doc.broken ? (
              <p className="text-muted-fg p-4 text-sm">{t("workflows.editor.broken")}</p>
            ) : (
              <WorkflowCanvas steps={doc.steps} problems={problems} selected={selected} onSelect={setSelected} />
            )}
          </div>
          {problems.length > 0 && (
            <div className="border-line max-h-40 shrink-0 overflow-y-auto border-t p-3">
              <WorkflowProblems problems={problems} onOpen={openProblem} />
            </div>
          )}
          {check.isError && <p role="alert" className="text-failed border-line border-t p-3 text-xs">{check.error.message}</p>}
        </div>
        {view === "draw" && !doc.broken && (
          <aside className="border-line overflow-y-auto border-t p-4 lg:w-96 lg:shrink-0 lg:border-s lg:border-t-0">
            {step
              ? <StepInspector key={step.index} doc={doc} step={step} onEdit={edit} onSelect={setSelected} onReveal={reveal} />
              : <WorkflowSettings doc={doc} onEdit={edit} />}
          </aside>
        )}
      </div>
      {running && info && (
        <RunWorkflowDialog workflow={info} onClose={() => setRunning(false)}
          onStarted={(run) => void navigate({ to: "/workflows", search: (s) => ({ ...validateRootSearch(s), tab: "runs", run }) })} />
      )}
      {leaving.status === "blocked" && (
        <AlertDialog open onOpenChange={(open) => !open && leaving.reset()}>
          <AlertDialogBackdrop />
          <AlertDialogContent className="modal-confirm">
            <AlertDialogTitle className="text-lg font-semibold">{t("workflows.editor.leaveTitle")}</AlertDialogTitle>
            <AlertDialogDescription className="text-muted-fg text-sm">{t("workflows.editor.leaveText")}</AlertDialogDescription>
            <div className="flex justify-end gap-2">
              <AlertDialogClose>{t("workflows.editor.stay")}</AlertDialogClose>
              <Button className="text-failed" data-agent-confirm={t("workflows.editor.leaveTitle")} onClick={() => leaving.proceed()}>{t("workflows.editor.discard")}</Button>
            </div>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </section>
  );
}

const NEW_STEPS = ["agent", "confirm", "tool", "reduce"] as const;
const NEW_ICON: Record<(typeof NEW_STEPS)[number], LucideIcon> = { agent: BotIcon, confirm: UserCheckIcon, tool: BlocksIcon, reduce: MergeIcon };

/** Acrescenta um passo depois do escolhido (ou no fim), já com o que ele precisa para valer. */
function AddStep({ steps, after, disabled, onAdd }: {
  steps: readonly StepDoc[];
  after?: number;
  disabled: boolean;
  onAdd: (fields: Record<string, unknown>) => void;
}) {
  const { t } = useTranslation();
  const add = (type: (typeof NEW_STEPS)[number]) => {
    const id = freeId(steps.map((step) => step.id), t(`workflows.newStep.${type}.id`));
    const name = t(`workflows.newStep.${type}.name`);
    const before = steps[after ?? steps.length - 1];
    const cite = before && before.type !== "confirm" && before.id ? before.id : undefined;
    if (type === "agent") {
      onAdd({ id, name, level: "standard", permission: "read-only", timeout: "15m", prompt: `${t("workflows.newStep.agent.prompt")}\n${cite ? `\n{{ steps.${cite}.output }}\n` : ""}` });
    } else if (type === "confirm") {
      onAdd({ id, name, type, message: t("workflows.newStep.confirm.message"), ...(before?.type === "agent" && cite ? { reviews: cite } : {}) });
    } else if (type === "tool") {
      onAdd({ id, name, type, tool: "" });
    } else {
      onAdd({ id, name, type, op: "concat", from: cite ? [`{{ steps.${cite}.output }}`] : [] });
    }
  };
  return (
    <Menu>
      <MenuTrigger disabled={disabled}><PlusIcon aria-hidden className="size-4" /> {t("workflows.editor.addStep")}</MenuTrigger>
      <MenuContent className="min-w-72">
        {NEW_STEPS.map((type) => {
          const Icon = NEW_ICON[type];
          return (
            <MenuItem key={type} onSelect={() => add(type)} className="h-auto items-start py-1.5">
              <Icon aria-hidden className="mt-0.5 size-4 shrink-0" />
              <span className="flex flex-col">
                <span>{t(`workflows.type.${type}`)}</span>
                <span className="text-muted-fg text-xs">{t(`workflows.typeHint.${type}`)}</span>
              </span>
            </MenuItem>
          );
        })}
      </MenuContent>
    </Menu>
  );
}
