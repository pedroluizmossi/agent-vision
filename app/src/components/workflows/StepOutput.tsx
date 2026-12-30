import type { WorkflowStepRun } from "@/api";
import { Markdown } from "@/components/Content";
import { StepListCards } from "@/components/workflows/StepListCards";
import { cx } from "@/lib/cx";
import type { StepList } from "@/lib/workflow-list";

/** A resposta de um passo: a divisão em cartões (`list`), o JSON com recuo ou o texto do agent. */
export function StepOutput({ step, list, className }: { step: Pick<WorkflowStepRun, "output" | "output_json">; list?: StepList | null; className?: string }) {
  if (list) return <StepListCards list={list} />;
  return (
    <div className={cx("bg-muted/50 max-h-96 overflow-auto rounded-md p-3 text-sm", className)}>
      {step.output_json != null
        ? <pre className="font-mono text-xs whitespace-pre-wrap wrap-anywhere">{JSON.stringify(step.output_json, null, 2)}</pre>
        : <Markdown text={step.output ?? ""} />}
    </div>
  );
}
