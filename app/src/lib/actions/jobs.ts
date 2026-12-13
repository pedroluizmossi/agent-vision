import { SquareIcon } from "lucide-react";
import type { Job } from "@/api";
import { isRunning } from "@/lib/jobs";
import { resourceAction, targetReader } from "./resource";

/**
 * Cancelar uma operação longa (job), declarado uma vez: a mesma ação na janela Atividade e na linha de andamento da
 * tela que pediu o job. O alvo é só dado; quem executa é o `JobActionHost`.
 */
export type JobTarget = { kind: "job"; job: Job };

export const jobOf = targetReader<JobTarget>("job", "job");

export const JOB_ACTIONS = [
  resourceAction("job", jobOf)("job.cancel", "activity.cancel", SquareIcon, [1, 0], {
    destructive: true,
    rule: ({ job }) => isRunning(job) && job.cancellable,
    // Já pedido, o daemon está encerrando: não há o que pedir de novo.
    enabled: (ctx) => !jobOf(ctx)?.job.cancel_requested,
  }),
];
