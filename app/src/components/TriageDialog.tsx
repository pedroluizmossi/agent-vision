import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, FileDiffIcon, MinusIcon, RefreshCwIcon, ScaleIcon, Trash2Icon } from "lucide-react";
import { AGENT_LABEL, isSettled, type ModelLevel, type Task, type TriageOpinion, type TriageOutcome, type WorktreeFate, type WorktreeTriage } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { useAskOpinions, useBuryWorktrees, useKnownSizes, useRefreshTriage, useWorktreeTriage } from "@/lib/daemon/worktree-triage";
import { basename, bytes } from "@/lib/format";
import { taskName } from "@/lib/task-name";
import { worktreeDelivery } from "@/lib/worktree-delivery";
import { MAX_OPINIONS, NO_MARKS, canAsk, groupByFate, isMarked, mark, setTriageOpen, useTriageOpen, type Marks } from "@/lib/worktree-triage";
import { CopyButton } from "./CopyButton";
import { CrowIcon } from "./CrowIcon";
import { Disclosure } from "./Disclosure";
import { Ago } from "./LiveTime";
import { ReviewDialog } from "./ReviewDialog";

const small = "h-auto px-2 py-1 text-xs";
/** Caminhos, branches e nomes de arquivo entram no texto como são. */
const plain = { interpolation: { escapeValue: false } };

/** O Coveiro: o que há em cada tarefa parada em revisão, e o descarte das que o usuário marcar. */
export function TriageDialog() {
  const open = useTriageOpen();
  return (
    <Dialog open={open} onOpenChange={setTriageOpen}>
      <DialogBackdrop />
      <DialogContent className="modal-lg h-[min(53rem,calc(100dvh-2rem))] gap-3 overflow-hidden">{open && <Triage />}</DialogContent>
    </Dialog>
  );
}

function Triage() {
  const { t } = useTranslation();
  const triage = useWorktreeTriage(true);
  const bury = useBuryWorktrees();
  const sizes = useKnownSizes();
  const [marks, setMarks] = useState<Marks>(NO_MARKS);
  const [confirming, setConfirming] = useState<"bury" | "ask" | null>(null);
  const [viewing, setViewing] = useState<Task | null>(null);
  const [done, setDone] = useState<{ outcomes: TriageOutcome[]; names: Map<string, string> } | null>(null);
  const items = triage.data?.items ?? [];
  const marked = items.filter((item) => isMarked(item, marks));
  const asked = marked.filter(canAsk);
  const size = new Map((sizes?.open ?? []).map((one) => [one.task.id, one.size_bytes]));
  const setAll = (group: readonly WorktreeTriage[], on: boolean) => setMarks((now) => mark(group, now, on));

  const discard = () => {
    const names = new Map(marked.map(({ task }) => [task.id, taskName(task)]));
    bury.mutateAsync(marked)
      .then((outcomes) => setDone({ outcomes, names }))
      .catch((e: Error) => toast.error(t("triage.buryError"), { description: e.message }));
  };

  return (
    <>
      <div className="flex items-start gap-3">
        <CrowIcon aria-hidden className="size-12 shrink-0" />
        <div className="min-w-0 flex-1 space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("triage.title")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("triage.description")}</DialogDescription>
        </div>
        <Button aria-label={t("triage.refresh")} title={t("triage.refresh")} onClick={() => void triage.refetch()} disabled={triage.isFetching || bury.isPending}>
          <RefreshCwIcon aria-hidden className={cx("size-4", triage.isFetching && "animate-spin motion-reduce:animate-none")} />
        </Button>
      </div>

      <div className="-mx-1 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-1" aria-busy={triage.isFetching}>
        {done && <Outcomes outcomes={done.outcomes} names={done.names} />}
        {triage.isPending && <p role="status" className="text-muted-fg text-sm">{t("triage.loading")}</p>}
        {triage.error && <p role="alert" className="text-failed text-sm">{t("triage.error", { message: triage.error.message, ...plain })}</p>}
        {triage.data && items.length === 0 && <p className="text-muted-fg text-sm">{t("triage.empty")}</p>}
        {groupByFate(items).map((group) => (
          <Group key={group.fate} fate={group.fate} items={group.items} marks={marks} busy={bury.isPending} sizes={size} onMark={setAll} onView={setViewing} />
        ))}
      </div>

      <div className="border-line flex flex-wrap items-center gap-2 border-t pt-3">
        <p role="status" className="text-muted-fg me-auto text-sm">
          {bury.isPending ? t("triage.burying") : t("triage.marked", { count: marked.length })}
        </p>
        <DialogClose>{t("triage.close")}</DialogClose>
        <Button onClick={() => setConfirming("ask")} disabled={asked.length === 0 || bury.isPending} title={t("triage.askHint")}>
          <ScaleIcon aria-hidden /> {t("triage.ask", { count: asked.length })}
        </Button>
        <Button className="text-failed" onClick={() => setConfirming("bury")} disabled={marked.length === 0 || bury.isPending || triage.isFetching}
          data-agent-confirm={t("triage.buryTitle", { count: marked.length })}>
          <Trash2Icon aria-hidden /> {t("triage.bury", { count: marked.length })}
        </Button>
      </div>

      <BuryConfirm open={confirming === "bury"} onClose={() => setConfirming(null)} items={marked} folder={triage.data?.patches ?? ""} onConfirm={discard} />
      <AskConfirm open={confirming === "ask"} onClose={() => setConfirming(null)} items={asked} onAsked={(items) => setAll(items, false)} />
      {viewing?.worktree && <ReviewDialog task={viewing} worktree={viewing.worktree} open onOpenChange={(next) => !next && setViewing(null)} />}
    </>
  );
}

function Mark({ label, checked, disabled, onChange }: { label: string; checked: boolean | "indeterminate"; disabled: boolean; onChange: (on: boolean) => void }) {
  return (
    <Checkbox aria-label={label} checked={checked} disabled={disabled} onCheckedChange={() => onChange(checked !== true)} className="mt-0.5 shrink-0">
      <CheckboxIndicator>{(state) => state.indeterminate ? <MinusIcon aria-hidden /> : <CheckIcon aria-hidden />}</CheckboxIndicator>
    </Checkbox>
  );
}

function Group({ fate, items, marks, busy, sizes, onMark, onView }: {
  fate: WorktreeFate;
  items: readonly WorktreeTriage[];
  marks: Marks;
  busy: boolean;
  sizes: ReadonlyMap<string, number | null>;
  onMark: (items: readonly WorktreeTriage[], on: boolean) => void;
  onView: (task: Task) => void;
}) {
  const { t } = useTranslation();
  const can = items.filter((item) => item.discardable);
  const on = can.filter((item) => isMarked(item, marks)).length;
  const title = t(`triage.fate.${fate}`);
  return (
    <section aria-labelledby={`triage-${fate}`}>
      <div className="flex items-start gap-2">
        {can.length > 0 && (
          <Mark label={t("triage.markAll", { group: title })} checked={on === 0 ? false : on === can.length ? true : "indeterminate"} disabled={busy} onChange={(on) => onMark(can, on)} />
        )}
        <div className="min-w-0">
          <h3 id={`triage-${fate}`} className="text-sm font-medium">{title} <span className="text-muted-fg tabular-nums">{items.length}</span></h3>
          <p className="text-muted-fg text-xs">{t(`triage.fate.${fate}.hint`)}</p>
        </div>
      </div>
      <ul aria-labelledby={`triage-${fate}`} className="border-line divide-line mt-2 flex flex-col divide-y rounded-lg border">
        {items.map((item) => (
          <Row key={item.task.id} item={item} checked={isMarked(item, marks)} busy={busy} size={sizes.get(item.task.id) ?? null}
            onMark={(on) => onMark([item], on)} onView={() => onView(item.task)} />
        ))}
      </ul>
    </section>
  );
}

function Row({ item, checked, busy, size, onMark, onView }: {
  item: WorktreeTriage;
  checked: boolean;
  busy: boolean;
  size: number | null;
  onMark: (on: boolean) => void;
  onView: () => void;
}) {
  const { t } = useTranslation();
  const { task, facts } = item;
  const name = taskName(task);
  const delivery = worktreeDelivery(task.worktree, t);
  const counts = [
    facts.commits > 0 && t("triage.commits", { count: facts.commits }),
    facts.uncommitted > 0 && t("triage.uncommitted", { count: facts.uncommitted }),
    facts.new_files > 0 && t("triage.newFiles", { count: facts.new_files }),
    facts.removed_files > 0 && t("triage.removedFiles", { count: facts.removed_files }),
  ].filter(Boolean);
  const ignored = facts.ignored.length + facts.ignored_more;
  return (
    <li aria-label={name} className="flex min-w-0 items-start gap-2 px-3 py-2">
      {item.discardable
        ? <Mark label={t("triage.mark", { task: name, ...plain })} checked={checked} disabled={busy} onChange={onMark} />
        : <span aria-hidden className="size-4 shrink-0" />}
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} onClick={() => setTriageOpen(false)}
          title={name} className="truncate text-sm hover:underline">{name}</Link>
        <p className="text-muted-fg flex flex-wrap gap-x-2 text-xs">
          <span>{basename(task.origin_dir ?? task.worktree?.repo ?? task.cwd)}</span>
          <span>{AGENT_LABEL[task.agent]}</span>
          <span className="tabular-nums"><Ago iso={task.finished_at ?? task.created_at} /></span>
          {size !== null && <span className="tabular-nums">{bytes(size)}</span>}
          {counts.map((text) => <span key={String(text)} className="tabular-nums">{text}</span>)}
          {facts.additions + facts.deletions > 0 && (
            <span className="tabular-nums"><span className="text-completed">+{facts.additions}</span> <span className="text-failed">−{facts.deletions}</span></span>
          )}
        </p>
        <p className="text-xs">
          {item.reason === "left_out_of_pull" && delivery ? delivery.text : t(`triage.reason.${item.reason}`, {
            branch: facts.into ?? "", commit: facts.proof?.slice(0, 8) ?? "", percent: facts.similarity ?? 0, error: item.error ?? "", ...plain,
          })}
          {item.fate === "lost" && ` ${t(!facts.commits ? "triage.lost.nothing" : facts.into ? "triage.lost.entered" : "triage.lost.work", { branch: facts.into ?? "", ...plain })}`}
          {item.fate === "merged" && !facts.in_main && ` ${t("triage.notMain")}`}
          {item.planned && ` ${t("triage.planned")}`}
        </p>
        {ignored > 0 && <p className="text-cancelled text-xs">{t("triage.ignored", { count: ignored, files: ignoredNames(item), ...plain })}</p>}
        {item.opinion && <Opinion opinion={item.opinion} />}
      </div>
      {facts.folder && facts.files > 0 && (
        <Button className={small} onClick={onView}>
          <FileDiffIcon aria-hidden className="size-3.5" />
          <span aria-hidden>{t("reviewQueue.view")}</span>
          <span className="sr-only">{t("reviewQueue.viewOf", { task: name, ...plain })}</span>
        </Button>
      )}
    </li>
  );
}

const ignoredNames = ({ facts }: WorktreeTriage) => [...facts.ignored, ...(facts.ignored_more > 0 ? [`+${facts.ignored_more}`] : [])].join(", ");

/** O laudo de um agent, ou a espera por ele. Só informa. */
function Opinion({ opinion }: { opinion: TriageOpinion }) {
  const { t } = useTranslation();
  const refresh = useRefreshTriage();
  const pending = !isSettled(opinion.status);
  const status = useTask(opinion.task_id).data?.status;
  // A tarefa do laudo acabou com a tela aberta: a triagem traz o que ela disse, uma vez.
  const asked = useRef(false);
  useEffect(() => {
    if (!pending || !status || !isSettled(status) || asked.current) return;
    asked.current = true;
    void refresh();
  }, [pending, status, refresh]);
  const link = <Link to="/tasks/$taskId" params={{ taskId: opinion.task_id }} search={(s) => s} onClick={() => setTriageOpen(false)} className="underline">{t("triage.opinion.open")}</Link>;
  if (pending) return <p role="status" className="text-muted-fg text-xs">{t("triage.opinion.pending")} {link}</p>;
  return (
    <div className="text-xs">
      <Disclosure summary={<span><strong className="font-medium">{t(`triage.opinion.${opinion.verdict ?? "none"}`)}</strong>{opinion.stale && ` ${t("triage.opinion.stale")}`}</span>}>
        <p className="text-muted-fg ps-5 break-words whitespace-pre-wrap">{opinion.text ?? t("triage.opinion.empty")}</p>
        <p className="ps-5">{link}</p>
      </Disclosure>
    </div>
  );
}

function BuryConfirm({ open, onClose, items, folder, onConfirm }: {
  open: boolean;
  onClose: () => void;
  items: readonly WorktreeTriage[];
  folder: string;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const gone = items.filter((item) => item.fate === "gone").length;
  const unsure = items.filter((item) => item.fate === "likely" || item.fate === "doubtful" || item.fate === "lost").length;
  const secret = items.filter((item) => item.facts.ignored.length > 0);
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      if (next) return;
      onClose();
      if (details.returnValue === "confirm") onConfirm();
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-sm">
        <AlertDialogTitle className="text-lg font-semibold">{t("triage.buryTitle", { count: items.length })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("triage.buryDescription")}</AlertDialogDescription>
        <ul className="flex list-disc flex-col gap-1 ps-5 text-sm">
          {items.length > gone && <li>{t("triage.copies", { count: items.length - gone })} <code className="font-mono text-xs break-all">{folder}</code></li>}
          {gone > 0 && <li>{t("triage.noCopies", { count: gone })}</li>}
          {unsure > 0 && <li className="text-cancelled">{t("triage.unsure", { count: unsure })}</li>}
          {secret.length > 0 && (
            <li className="text-cancelled">
              {t("triage.ignoredLost")}
              <ul className="text-fg max-h-40 overflow-y-auto">
                {secret.map((item) => <li key={item.task.id} className="text-xs break-words">{taskName(item.task)}: <span className="font-mono">{ignoredNames(item)}</span></li>)}
              </ul>
            </li>
          )}
        </ul>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("triage.bury", { count: items.length })}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function AskConfirm({ open, onClose, items, onAsked }: {
  open: boolean;
  onClose: () => void;
  items: readonly WorktreeTriage[];
  onAsked: (items: readonly WorktreeTriage[]) => void;
}) {
  const { t } = useTranslation();
  const ask = useAskOpinions();
  const [level, setLevel] = useState<ModelLevel>("light");
  const few = items.slice(0, MAX_OPINIONS);
  const send = () => ask.mutateAsync({ ids: few.map(({ task }) => task.id), level })
    // Ter laudo pedido não é querer descartar.
    .then(() => { onAsked(few); toast.success(t("triage.asked", { count: few.length })); })
    .catch((e: Error) => toast.error(t("triage.askError"), { description: e.message }));
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      if (next) return;
      onClose();
      if (details.returnValue === "confirm") void send();
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-sm">
        <AlertDialogTitle className="text-lg font-semibold">{t("triage.askTitle", { count: few.length })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("triage.askDescription")}</AlertDialogDescription>
        {items.length > few.length && <p className="text-sm">{t("triage.askLimit", { count: MAX_OPINIONS })}</p>}
        <SegmentedControl aria-label={t("triage.level")} value={level} onValueChange={(v) => (v === "light" || v === "standard") && setLevel(v)}>
          <SegmentedControlIndicator />
          <SegmentedControlItem value="light">{t("levels.light")}</SegmentedControlItem>
          <SegmentedControlItem value="standard">{t("levels.standard")}</SegmentedControlItem>
        </SegmentedControl>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm">{t("triage.ask", { count: few.length })}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** O que houve com cada tarefa marcada, e onde a cópia ficou. */
function Outcomes({ outcomes, names }: { outcomes: readonly TriageOutcome[]; names: ReadonlyMap<string, string> }) {
  const { t } = useTranslation();
  const failed = outcomes.filter((one) => one.error !== null);
  // Erro com cópia: a worktree já tinha saído, e só a gravação falhou.
  const unsaved = failed.filter((one) => one.patch !== null).length;
  const kept = failed.length - unsaved;
  return (
    <section aria-label={t("triage.result")} className="border-line rounded-lg border px-3 py-2">
      <p role="status" className="text-sm font-medium">
        {t("triage.buried", { count: outcomes.length - failed.length })}{kept > 0 && ` ${t("triage.kept", { count: kept })}`}
        {unsaved > 0 && ` ${t("triage.unsaved", { count: unsaved })}`}
      </p>
      <ul className="mt-1 flex max-h-48 flex-col gap-1 overflow-y-auto text-xs">
        {[...failed, ...outcomes.filter((one) => one.error === null)].map((one) => (
          <li key={one.id} className="min-w-0">
            <span>{names.get(one.id)}</span>
            {one.error !== null && <span className="text-failed block">{one.error}</span>}
            {one.patch === null
              ? one.error === null && <span className="text-muted-fg block">{t("triage.noCopy")}</span>
              : <span className="text-muted-fg flex min-w-0 items-center gap-1"><span title={one.patch} className="truncate font-mono">{one.patch}</span><CopyButton text={one.patch} label={t("triage.copyPath")} /></span>}
          </li>
        ))}
      </ul>
    </section>
  );
}
