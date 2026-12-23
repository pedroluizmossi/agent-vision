import type { WorkflowStepRun } from "@/api";
import { Markdown } from "@/components/Content";
import { cx } from "@/lib/cx";

/** A resposta de um passo: o JSON com recuo ou o texto do agent. */
export function StepOutput({ step, className }: { step: Pick<WorkflowStepRun, "output" | "output_json">; className?: string }) {
  return (
    <div className={cx("bg-muted/50 max-h-96 overflow-auto rounded-md p-3 text-sm", className)}>
      {step.output_json != null
        ? <pre className="font-mono text-xs whitespace-pre-wrap wrap-anywhere">{JSON.stringify(step.output_json, null, 2)}</pre>
        : <Markdown text={step.output ?? ""} />}
    </div>
  );
}
