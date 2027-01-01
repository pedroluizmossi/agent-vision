import { Suspense, lazy, useMemo, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectItemIndicator, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { PencilIcon, PlusIcon } from "lucide-react";
import { api, type PlannedWorkChildInput, type PlannedWorkFields, type PlannedWorkItem, type PlannedWorkKind, type Project } from "@/api";
import { PARENT_KIND, saveWork, usePlannedWork, WORK_KINDS } from "@/lib/planned-work";
import { criteriaLines, MAX_NEW_WORK_ITEMS, type WorkProposal } from "@/lib/planned-work-assistant";
import { PlannedWorkChildren, type WorkChildDraft } from "./PlannedWorkChildren";
import { WorkItemInsights } from "./WorkItemInsights";

// Traz o Markdown da conversa: só carrega com o editor aberto.
const PlannedWorkAssistant = lazy(() => import("./PlannedWorkAssistant").then((m) => ({ default: m.PlannedWorkAssistant })));

interface EditorProps {
  parentItem?: PlannedWorkItem;
  projectId: string;
  items: PlannedWorkItem[];
  item?: PlannedWorkItem;
  onSaved: (item: PlannedWorkItem) => void;
  /** Mensagem já escrita no assistente, para o usuário só enviar. */
  question?: string;
}

/** O editor sem gatilho próprio, para uma ação de outra peça. */
export function PlannedWorkEditorDialog({ onOpenChange, ...props }: EditorProps & { onOpenChange: (open: boolean) => void }) {
  const { t } = useTranslation();
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="modal-xl lg:overflow-clip">
        <DialogTitle>{t(props.item ? "plannedWork.edit" : "plannedWork.create")}</DialogTitle>
        <EditorForm {...props} open />
      </DialogContent>
    </Dialog>
  );
}

export function PlannedWorkEditor(props: EditorProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [session, setSession] = useState(0);
  const title = t(props.item ? "plannedWork.edit" : "plannedWork.create");
  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) setSession((value) => value + 1);
      setOpen(next);
    }}>
      <DialogTrigger data-variant={props.item ? undefined : "solid"}>
        {props.item ? <PencilIcon aria-hidden /> : <PlusIcon aria-hidden />} {title}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-xl lg:overflow-clip">
        <DialogTitle>{title}</DialogTitle>
        <EditorForm key={session} {...props} open={open} onSaved={(item) => {
          props.onSaved(item);
          setOpen(false);
        }} />
      </DialogContent>
    </Dialog>
  );
}

/** Cria um item num projeto a escolher. Sem `onSaved`, leva ao item no Plano. */
export function CreatePlannedWorkDialog({ open, onOpenChange, projects, initialProjectId, finalFocus, onSaved }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  projects: Project[];
  initialProjectId?: string;
  finalFocus?: () => HTMLElement | null;
  onSaved?: (item: PlannedWorkItem) => void;
}) {
  const navigate = useNavigate();
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="modal-xl lg:overflow-clip" finalFocus={finalFocus}>
        <DialogTitle>{t("plannedWork.create")}</DialogTitle>
        <DialogDescription>{t("work.new.description")}</DialogDescription>
        {open && <CreateInProject projects={projects} initialProjectId={initialProjectId}
          onSaved={(item) => {
            onOpenChange(false);
            if (onSaved) onSaved(item);
            else void navigate({
              to: "/board/$projectId", params: { projectId: item.project_id }, search: (s) => ({ ...s, view: "plan", item: item.id }),
            });
          }} />}
      </DialogContent>
    </Dialog>
  );
}

function CreateInProject({ projects, initialProjectId, onSaved }: {
  projects: Project[];
  initialProjectId?: string;
  onSaved: (item: PlannedWorkItem) => void;
}) {
  const { t } = useTranslation();
  const query = useQueryClient();
  const [projectId, setProjectId] = useState(() =>
    projects.find((project) => project.id === initialProjectId)?.id ?? (projects.length === 1 ? projects[0].id : ""));
  const project = projects.find((project) => project.id === projectId);
  const backlog = usePlannedWork(projectId, !!project);
  const options = projects.map((project) => ({ value: project.id, label: project.name }));
  return (
    <>
      <Field>
        <FieldLabel>{t("work.new.project")}</FieldLabel>
        <Select value={project?.id ?? null} items={options} onValueChange={(value) => setProjectId(value ?? "")}>
          <SelectTrigger className="w-full"><SelectValue placeholder={t("work.new.chooseProject")} /></SelectTrigger>
          <SelectContent>
            {options.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
          </SelectContent>
        </Select>
      </Field>
      {project && backlog.data ? (
        <EditorForm key={project.id} projectId={project.id} items={backlog.data} open onSaved={(item) => {
          void saveWork(query, item);
          onSaved(item);
        }} />
      ) : (
        <>
          {project && (backlog.isError
            ? <p role="alert" className="text-failed text-sm">{backlog.error.message}</p>
            : <p role="status" className="text-muted-fg text-sm">{t("plannedWork.loading")}</p>)}
          <div className="flex justify-end"><DialogClose>{t("projects.cancel")}</DialogClose></div>
        </>
      )}
    </>
  );
}

function childPayload(items: WorkChildDraft[]): { children: PlannedWorkChildInput[]; count: number; complete: boolean } {
  let count = 0;
  let complete = true;
  const children = items.map(({ kind, title, description, criteria, children }) => {
    const nested = childPayload(children);
    count += 1 + nested.count;
    complete &&= !!title.trim() && nested.complete;
    return { kind, title: title.trim(), description: description.trim(), criteria: criteriaLines(criteria), children: nested.children };
  });
  return { children, count, complete };
}

function EditorForm({ projectId, item, parentItem, items, open, onSaved, question }: EditorProps & { open: boolean }) {
  const { t } = useTranslation();
  const [kind, setKind] = useState<PlannedWorkKind>(item?.kind ?? (parentItem?.kind === "epic" ? "feature" : "task"));
  const [title, setTitle] = useState(item?.title ?? "");
  const [description, setDescription] = useState(item?.description ?? "");
  const [parent, setParent] = useState(item?.parent_id ?? parentItem?.id ?? "none");
  const [criteria, setCriteria] = useState(item?.criteria.join("\n") ?? "");
  const [dependencies, setDependencies] = useState(item?.dependencies ?? []);
  const [review, setReview] = useState(item?.review_required ?? false);
  const [integration, setIntegration] = useState(item?.integration_required ?? false);
  const [diagnose, setDiagnose] = useState(item?.diagnose_first ?? false);
  const childKey = useRef(0);
  const [childDrafts, setChildDrafts] = useState<Record<PlannedWorkKind, WorkChildDraft[]>>({ epic: [], feature: [], task: [] });
  const childDraft = childDrafts[kind];
  const { children, count, complete } = useMemo(() => childPayload(childDraft), [childDraft]);
  const setChildren = (next: WorkChildDraft[]) => setChildDrafts((drafts) => ({ ...drafts, [kind]: next }));
  const makeChild = (kind: WorkChildDraft["kind"]): WorkChildDraft => ({
    key: ++childKey.current, kind, title: "", description: "", criteria: "", children: [],
  });
  const loadChild = (child: PlannedWorkChildInput): WorkChildDraft => ({
    ...makeChild(child.kind), title: child.title, description: child.description ?? "",
    criteria: child.criteria?.join("\n") ?? "", children: (child.children ?? []).map(loadChild),
  });
  const save = useMutation({
    mutationFn: (fields: PlannedWorkFields) => item
      ? api.updatePlannedWork(projectId, item.id, fields)
      : api.createPlannedWork(projectId, { ...fields, kind }),
    onSuccess: onSaved,
  });
  const canSave = !!title.trim() && complete && !save.isPending;
  const workOption = (work: PlannedWorkItem) => ({
    value: work.id,
    label: t("plannedWork.itemLabel", { kind: t(`plannedWork.kind.${work.kind}`), title: work.title }),
  });
  const parents = [
    { value: "none", label: t("plannedWork.noParent") },
    ...items.filter((work) => work.kind === PARENT_KIND[kind]).map(workOption),
  ];
  const options = items.filter((work) => work.kind === "task" && work.id !== item?.id).map(workOption);
  const apply = (proposal: WorkProposal) => {
    switch (proposal.field) {
      case "title": setTitle(proposal.value); break;
      case "description": setDescription(proposal.value); break;
      case "criteria": setCriteria(proposal.value); break;
      case "parent_id": setParent(proposal.value ?? "none"); break;
      case "dependencies": setDependencies(proposal.value); break;
      case "children": setChildren(proposal.value.map(loadChild)); break;
    }
  };
  const draft = useMemo(() => ({
    kind, title, description, parent_id: parent === "none" ? null : parent, criteria,
    dependencies: kind === "task" ? dependencies : [], review_required: review, integration_required: integration, children,
  }), [kind, title, description, parent, criteria, dependencies, review, integration, children]);
  const fields = (
    <div className="flex flex-col gap-4 lg:min-h-0 lg:flex-1 lg:overflow-y-auto lg:overscroll-contain lg:p-1">
      {open && <WorkItemInsights draft={draft} backlog={items} itemId={item?.id} />}
      <Field>
        <FieldLabel>{t("plannedWork.itemTitle")}</FieldLabel>
        <Input required value={title} onValueChange={setTitle} />
      </Field>
      {!item && (
        <Field>
          <FieldLabel>{t("plannedWork.itemKind")}</FieldLabel>
          <Select value={kind} onValueChange={(value) => {
            if (value === null) return;
            setKind(value);
            setParent("none");
          }}>
            <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
            <SelectContent>
              {WORK_KINDS.map((value) => <SelectItem key={value} value={value}>{t(`plannedWork.kind.${value}`)}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
      )}
      {PARENT_KIND[kind] !== null && (
        <Field>
          <FieldLabel>{t("plannedWork.parent")}</FieldLabel>
          <Select value={parent} items={parents} onValueChange={(value) => setParent(value ?? "none")}>
            <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
            <SelectContent>
              {parents.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
      )}
      <Field>
        <FieldLabel>{t("plannedWork.description")}</FieldLabel>
        <Textarea value={description} onValueChange={setDescription} />
      </Field>
      <Field>
        <FieldLabel>{t("plannedWork.criteria")}</FieldLabel>
        <Textarea value={criteria} onValueChange={setCriteria} />
        <FieldDescription>{t("plannedWork.onePerLine")}</FieldDescription>
      </Field>
      {kind === "task" && (
      <Field>
        <FieldLabel>{t("plannedWork.dependencies")}</FieldLabel>
        <Select multiple items={options} value={dependencies} disabled={options.length === 0} onValueChange={setDependencies}>
          <SelectTrigger className="w-full">
            <SelectValue maxLabels={2} placeholder={t("plannedWork.noDependencies")} />
          </SelectTrigger>
          <SelectContent>
            {options.map(({ value, label }) => (
              <SelectItem key={value} value={value}>{label}<SelectItemIndicator /></SelectItem>
            ))}
          </SelectContent>
        </Select>
        <FieldDescription>{t("plannedWork.dependenciesHint")}</FieldDescription>
      </Field>
      )}
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={review} onCheckedChange={(value) => setReview(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireReview")}</FieldLabel>
      </Field>
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={integration} onCheckedChange={(value) => setIntegration(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireIntegration")}</FieldLabel>
      </Field>
      {kind === "task" && (
        <Field>
          <div className="flex items-center gap-2">
            <Checkbox checked={diagnose} onCheckedChange={(value) => setDiagnose(value === true)}><CheckboxIndicator /></Checkbox>
            <FieldLabel>{t("plannedWork.diagnoseFirst")}</FieldLabel>
          </div>
          <FieldDescription>{t("plannedWork.diagnoseFirstHint")}</FieldDescription>
        </Field>
      )}
      {kind !== "task" && <PlannedWorkChildren kind={kind} items={childDraft} onChange={setChildren}
        makeChild={makeChild} full={count >= MAX_NEW_WORK_ITEMS} />}
    </div>
  );
  const form = (
    <form className="flex min-h-0 min-w-0 flex-col gap-3" onSubmit={(event) => {
      event.preventDefault();
      if (!canSave) return;
      save.mutate({
        title: title.trim(),
        description: description.trim(),
        parent_id: parent === "none" ? null : parent,
        criteria: criteriaLines(criteria),
        dependencies: kind === "task" ? dependencies : [],
        review_required: review,
        integration_required: integration,
        diagnose_first: kind === "task" && diagnose,
        ...(children.length ? { children } : {}),
      });
    }}>
      {fields}
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
      <div className="flex shrink-0 justify-end gap-2">
        <DialogClose disabled={save.isPending}>{t("projects.cancel")}</DialogClose>
        <Button type="submit" data-variant="solid" disabled={!canSave}>
          {t("plannedWork.save")}
        </Button>
      </div>
    </form>
  );
  return (
    <div className="grid gap-4 lg:h-[min(70dvh,44rem)] lg:min-h-0 lg:grid-cols-2 lg:grid-rows-[minmax(0,1fr)]">
      {form}
      <Suspense><PlannedWorkAssistant open={open} projectId={projectId} itemId={item?.id} items={items} apply={apply} draft={draft} initialQuestion={question} /></Suspense>
    </div>
  );
}
