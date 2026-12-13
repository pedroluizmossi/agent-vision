// A ação principal de um item planejado, pequena, para a linha do Plano e o cartão do Trabalho, e o menu de
// contexto do item. As regras e a execução são das ações `planned.*` (`lib/actions/planned.ts`); aqui só
// escolhe qual mostrar. O estado é do daemon: tudo aqui só pede a ação.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { PlannedWorkItem } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { ActionContent, ContextRoot } from "@/components/menus/ActionMenu";
import { runAction } from "@/lib/actions";
import { acceptable } from "@/lib/actions/planned";
import { useTask } from "@/lib/daemon";
import { canExecute, type WorkIndex } from "@/lib/planned-work";

export interface WorkActionHandlers {
  /** Aceita o item em revisão; com integração, filhos ou dependências a conferir, abre o detalhe. */
  accept: (item: PlannedWorkItem) => void;
  /** Abre o Delegar com o item; um item que não pode receber execução agora abre o detalhe. */
  delegate: (item: PlannedWorkItem) => void;
  /** Pedir ajustes (em revisão) ou Responder (em espera): abre o diálogo com o texto. */
  reply: (item: PlannedWorkItem) => void;
}

/** As ações sem botão (o arrastar, trazer e delegar): o que a ação recusa abre o detalhe do item. */
export function useWorkActions(index: WorkIndex): WorkActionHandlers {
  const { t } = useTranslation();
  const open = (item: PlannedWorkItem) => runAction("planned.open", { kind: "planned", item, index });
  return {
    accept: (item) => { if (!runAction("planned.accept", { kind: "planned", item, index })) open(item); },
    delegate: (item) => {
      if (runAction("planned.execute", { kind: "planned", item, index })) return;
      if (!canExecute(item)) toast.error(t("plannedWork.cannotExecute"), { description: t(`plannedWork.blockedBy.${item.blocked!}`) });
      open(item);
    },
    reply: (item) => {
      const id = item.status === "in_review" ? "planned.requestChanges" : "planned.reply";
      if (!runAction(id, { kind: "planned", item, index })) open(item);
    },
  };
}

const SMALL = "h-6 px-2 text-xs";

type WorkProps = { item: PlannedWorkItem; index: WorkIndex };

export function WorkActions({ item, index }: WorkProps) {
  const { t } = useTranslation();
  const target = { kind: "planned" as const, item, index };
  const execution = useTask(item.status === "accepted" ? "" : item.execution_id ?? "");
  if (item.status === "in_review") {
    // Sem poder aceitar já, o botão abre o detalhe, que diz o que falta.
    return <div className="flex flex-wrap items-center gap-1">
      <ActionButton id={acceptable(target) ? "planned.accept" : "planned.open"} target={target} variant="solid" className={SMALL}>
        {t("boardPlan.accept")}
      </ActionButton>
      <ActionButton id="planned.requestChanges" target={target} className={SMALL} noIcon />
    </div>;
  }
  if (item.status === "waiting" && item.execution_id && execution.data !== null) {
    return <ActionButton id="planned.reply" target={target} variant="solid" className={SMALL} noIcon />;
  }
  if (canExecute(item)) return <ActionButton id="planned.execute" target={target} className={SMALL} noIcon />;
  return <ActionButton id="planned.split" target={target} className={SMALL} noIcon />;
}

export function WorkMenu({ item, index, children }: WorkProps & { children: ReactNode }) {
  return <ContextRoot content={(open) => <ActionContent open={open} target={{ kind: "planned", item, index }} />}>{children}</ContextRoot>;
}
