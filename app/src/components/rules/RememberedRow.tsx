// "Lembrou de N regras suas e M conversas", no começo da conversa (`task.remembered`): o que o daemon entregou ao agent. Fechada
// por padrão; aberta, dá para esquecer uma regra (com Desfazer) e ir às conversas.
import { Fragment, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { toast } from "@ui-sdk/react/toast";
import { BookmarkIcon, ChevronDownIcon, XIcon } from "lucide-react";
import type { Preference, RuleOwner } from "@/api";
import type { Remembered, RememberedRule } from "@/bindings/core";
import { cx } from "@/lib/cx";
import { useAgentPreferences, useRemoveAgentPreference, useSaveAgentPreference, useTask } from "@/lib/daemon";
import { ownerKey, useOwnerName } from "@/lib/rules";
import { NoteAction } from "./RuleNote";

/** A linha da conversa que começou sabendo; sem nada lembrado, não há linha. */
export function RememberedItem({ taskId }: { taskId: string }) {
  const remembered = useTask(taskId).data?.remembered;
  const total = remembered ? remembered.rules.length + remembered.tasks.length + remembered.decisions.length : 0;
  if (!remembered || total === 0) return null;
  return <li><RememberedRow remembered={remembered} /></li>;
}

/** Agrupa na ordem em que vieram: o daemon já as entrega por dono. */
function groups<T>(items: readonly T[], key: (item: T) => string): T[][] {
  const found = new Map<string, T[]>();
  for (const item of items) found.set(key(item), [...(found.get(key(item)) ?? []), item]);
  return [...found.values()];
}

function RememberedRow({ remembered: { rules, tasks, decisions } }: { remembered: Remembered }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const counted = [
    rules.length > 0 && t("rules.remembered.rules", { count: rules.length }),
    tasks.length > 0 && t("rules.remembered.tasks", { count: tasks.length }),
  ].filter((part): part is string => !!part);
  const parts = counted.length ? counted : [t("rules.remembered.decisions", { count: decisions.length })];
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="flex flex-col gap-1.5">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent p-0 text-start text-xs font-normal">
        <BookmarkIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 break-words">
          {t("rules.remembered.intro")}{" "}
          {parts.map((part, i) => (
            <Fragment key={part}>
              {i > 0 && ` ${t("rules.remembered.and")} `}
              <span className="text-fg/80 font-semibold">{part}</span>
            </Fragment>
          ))}
        </span>
        <ChevronDownIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-180" />
      </CollapsibleTrigger>
      <CollapsiblePanel>
        {open && <RememberedDetail rules={rules} tasks={tasks} decisions={decisions} />}
      </CollapsiblePanel>
    </Collapsible>
  );
}

function RememberedDetail({ rules, tasks, decisions }: Remembered) {
  const { t } = useTranslation();
  const list = useAgentPreferences();
  const ownerName = useOwnerName();
  const heading = (owner: RuleOwner) =>
    owner.kind === "everywhere" ? t("rules.remembered.everywhere")
      : owner.kind === "assistant" ? t("rules.remembered.onlyAssistant")
        : t("rules.remembered.only", { name: ownerName(owner) });
  return (
    <div className="border-line bg-muted/30 divide-line flex flex-col divide-y rounded-lg border text-xs">
      {groups(rules, (rule) => ownerKey(rule.owner)).map((group) => (
        <Section key={ownerKey(group[0]!.owner)} title={heading(group[0]!.owner)}>
          {group.map((rule) => <RememberedRuleItem key={rule.id} rule={rule} list={list.data} fetching={list.isFetching} />)}
        </Section>
      ))}
      {tasks.length > 0 && (
        <Section title={t("rules.remembered.recent")}>
          {tasks.map((task) => (
            <li key={task.id} className="flex items-start justify-between gap-3">
              <ConversationLink id={task.id} className="min-w-0 wrap-anywhere">{task.title}</ConversationLink>
              <span className={cx("max-w-[45%] shrink-0 text-end wrap-anywhere", task.good ? "text-completed" : "text-muted-fg")}>{task.outcome}</span>
            </li>
          ))}
        </Section>
      )}
      {groups(decisions, (decision) => decision.about).map((group) => (
        <Section key={group[0]!.about} title={t("rules.remembered.decided", { about: group[0]!.about })}>
          {group.map((decision) => (
            <li key={`${decision.task_id}:${decision.at}:${decision.question}`} className="flex flex-col wrap-anywhere">
              <ConversationLink id={decision.task_id} className="text-muted-fg">{decision.question}</ConversationLink>
              <span>{decision.answer}</span>
            </li>
          ))}
        </Section>
      ))}
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="px-2.5 py-1.5">
      <h5 className="text-muted-fg mb-0.5 font-semibold">{title}</h5>
      <ul aria-label={title} className="flex flex-col gap-0.5">{children}</ul>
    </div>
  );
}

function ConversationLink({ id, className, children }: { id: string; className?: string; children: ReactNode }) {
  // Um chat abre em `/chat`: a própria rota leva até lá.
  return <Link to="/tasks/$taskId" params={{ taskId: id }} search={(s) => s} className={cx("hover:underline", className)}>{children}</Link>;
}

function RememberedRuleItem({ rule, list, fetching }: { rule: RememberedRule; list: Preference[] | undefined; fetching: boolean }) {
  const { t } = useTranslation();
  const remove = useRemoveAgentPreference();
  const save = useSaveAgentPreference();
  // Refeita pelo Desfazer, a regra ganha outro id.
  const [id, setId] = useState(rule.id);
  // A regra como estava, para o Desfazer.
  const [forgotten, setForgotten] = useState<Pick<Preference, "text" | "owner" | "said" | "task_id"> | null>(null);
  const current = list?.find((item) => item.id === id);
  const gone = forgotten !== null || (list !== undefined && !fetching && !current);
  const busy = remove.isPending || save.isPending;
  const forget = () => {
    const before = current ?? { text: rule.text, owner: rule.owner };
    void remove.mutateAsync(id).then(() => setForgotten(before))
      .catch((e: Error) => void toast.error(t("rules.removeError"), { description: e.message }));
  };
  const undo = () => {
    if (!forgotten) return;
    const { text, owner, said, task_id } = forgotten;
    void save.mutateAsync({ text, owner, said: said ?? undefined, task_id: task_id ?? undefined })
      .then((saved) => { setId(saved.id); setForgotten(null); })
      .catch((e: Error) => void toast.error(t("rules.removeError"), { description: e.message }));
  };
  return (
    <li className="flex items-start justify-between gap-3">
      <span className={cx("min-w-0 wrap-anywhere", gone && "text-muted-fg line-through")}>{rule.text}</span>
      {forgotten ? (
        <NoteAction disabled={busy} onClick={undo}>{t("rules.undo")}</NoteAction>
      ) : !gone && (
        <Button
          disabled={busy}
          onClick={forget}
          aria-label={t("rules.remembered.forget", { text: rule.text })}
          title={t("rules.remembered.forgetShort")}
          className="text-muted-fg hover:text-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none"
        >
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      )}
    </li>
  );
}
