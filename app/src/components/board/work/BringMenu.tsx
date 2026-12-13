import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuGroupLabel, MenuItem, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { ChevronDownIcon } from "lucide-react";
import type { PlannedWorkKind, Project, Task } from "@/api";
import { dayMonth } from "@/lib/format";
import type { InboxEntry } from "./model";
import type { BringOptions } from "./use-inbox";
import { defineControl } from "@/lib/control-actions";

const adoptHintAction = defineControl("bringMenu.adoptHint", "boardWork.adoptHint");
const bringDelegateAction = defineControl("bringMenu.bringDelegate", "boardWork.bringDelegate");
const bringAction = defineControl("bringMenu.bring", "contextMenu.actions");
const adoptOfAction = defineControl("bringMenu.adoptOf", "boardWork.adoptOf");


/** Pede para trazer um item: quem recebe resolve o projeto (o lembrado, o único ou perguntando). */
export type BringRequest = (entry: InboxEntry, kind: PlannedWorkKind, options?: BringOptions & { projectId?: string }) => void;

/**
 * Trazer, num botão só: o clique faz o sugerido (ligar a execução que já existe ou trazer no nível do tipo) e o menu
 * traz o resto: os outros níveis, trazer e delegar, as outras execuções e o projeto.
 */
type BringProps = {
  entry: InboxEntry;
  /** Os projetos em que o item pode entrar. */
  projects: Project[];
  /** O projeto que vai recebê-lo; `null` pergunta. */
  target: string | null;
  executions: readonly { task: Task; projectId: string }[];
  busy: boolean;
  onBring: BringRequest;
  onTarget?: (projectId: string) => void;
};

export function BringMenu(props: BringProps) {
  const { entry, executions, busy, onBring } = props;
  const { t } = useTranslation();
  const { item } = entry;
  // Um item de vários projetos segue a política do primeiro deles, de onde a lista veio.
  const kind = item.plan_kind ?? "task";
  const named = (action: string) => t("boardWork.bringTitle", { action, title: item.title });
  const [latest] = executions;
  const adopt = ({ task, projectId }: { task: Task; projectId: string }) => onBring(entry, "task", { adopt: task.id, projectId });
  const primary = latest ? t("boardWork.adopt") : t(`boardWork.bring.${kind}`);
  return (
    <span className="inline-flex">
      <Button
        title={latest ? t("boardWork.adoptHint") : named(primary)}
        className="h-auto rounded-e-none px-2 py-0.5 text-xs"
        {...adoptHintAction.button(() => (latest ? adopt(latest) : onBring(entry, kind)), { disabled: busy })}
      >
        {primary}
      </Button>
      <Menu>
        <MenuTrigger
          disabled={busy}
          aria-label={named(t("boardWork.moreWays"))}
          title={t("boardWork.moreWays")}
          className="h-auto rounded-s-none border-s-0 px-1 py-0.5 text-xs"
        >
          <ChevronDownIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
        <MenuContent className="min-w-56">
          <BringItems {...props} />
        </MenuContent>
      </Menu>
    </span>
  );
}

export function BringItems({ entry, projects, target, executions, busy, onBring, onTarget }: BringProps) {
  const { t } = useTranslation();
  const kind = entry.item.plan_kind ?? "task";
  const levels = [...new Set<PlannedWorkKind>([kind, "feature", "task"])];
  return <>
    <MenuItem value="delegate" {...bringDelegateAction.item(() => onBring(entry, "task", { delegate: true }), { disabled: busy })}>{t("boardWork.bringDelegate")}</MenuItem>
    {levels.map((level) => (
      <MenuItem key={level} value={level} {...bringAction.item(() => onBring(entry, level), { disabled: busy })}>{t(`boardWork.bring.${level}`)}</MenuItem>
    ))}
    {executions.length > 0 && <MenuSeparator />}
    {executions.slice(0, 5).map(({ task, projectId }) => (
      <MenuItem key={task.id} value={`adopt:${task.id}`} {...adoptOfAction.item(() => onBring(entry, "task", { adopt: task.id, projectId }), { disabled: busy })}>
        {t("boardWork.adoptOf", {
          date: dayMonth(task.created_at),
          turns: t("workItems.turns", { count: task.turns }),
          project: projects.find((project) => project.id === projectId)?.name ?? "",
        })}
      </MenuItem>
    ))}
    {onTarget && projects.length > 1 && (
      <>
        <MenuSeparator />
        <MenuRadioGroup value={target ?? ""} onValueChange={(next) => typeof next === "string" && onTarget(next)}>
          <MenuGroupLabel className="text-muted-fg text-xs">{t("boardWork.intoProject")}</MenuGroupLabel>
          {projects.map((project) => (
            <MenuRadioItem key={project.id} value={project.id}>
              <MenuItemIndicator />
              {project.name}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </>
    )}
  </>;
}
