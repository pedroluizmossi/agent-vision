import { useState } from "react";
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
import { api, type PlannedWorkFields, type PlannedWorkItem, type PlannedWorkKind, type Project } from "@/api";
import { PARENT_KIND, plannedWorkKey, usePlannedWork, WORK_KINDS } from "@/lib/planned-work";

interface EditorProps {
  projectId: string;
  items: PlannedWorkItem[];
  item?: PlannedWorkItem;
  onSaved: (item: PlannedWorkItem) => void;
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
      <DialogContent className="modal-sm">
        <DialogTitle>{title}</DialogTitle>
        <EditorForm key={session} {...props} onSaved={(item) => {
          props.onSaved(item);
          setOpen(false);
        }} />
      </DialogContent>
    </Dialog>
  );
}

export function CreatePlannedWorkDialog({ open, onOpenChange, projects, initialProjectId, finalFocus }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  projects: Project[];
  initialProjectId?: string;
  finalFocus: () => HTMLElement | null;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="modal-sm" finalFocus={finalFocus}>
        <DialogTitle>{t("plannedWork.create")}</DialogTitle>
        <DialogDescription>{t("work.new.description")}</DialogDescription>
        {open && <CreateInProject projects={projects} initialProjectId={initialProjectId}
          onSaved={() => onOpenChange(false)} />}
      </DialogContent>
    </Dialog>
  );
}

function CreateInProject({ projects, initialProjectId, onSaved }: {
  projects: Project[];
  initialProjectId?: string;
  onSaved: () => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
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
        <EditorForm key={project.id} projectId={project.id} items={backlog.data} onSaved={(item) => {
          query.setQueryData<PlannedWorkItem[]>(plannedWorkKey(project.id), (items) => [...(items ?? []), item]);
          void query.invalidateQueries({ queryKey: plannedWorkKey(project.id) });
          onSaved();
          void navigate({ to: "/projects/$projectId/backlog", params: { projectId: project.id } });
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

function EditorForm({ projectId, item, items, onSaved }: EditorProps) {
  const { t } = useTranslation();
  const [kind, setKind] = useState<PlannedWorkKind>(item?.kind ?? "task");
  const [title, setTitle] = useState(item?.title ?? "");
  const [description, setDescription] = useState(item?.description ?? "");
  const [parent, setParent] = useState(item?.parent_id ?? "none");
  const [criteria, setCriteria] = useState(item?.criteria.join("\n") ?? "");
  const [dependencies, setDependencies] = useState(item?.dependencies ?? []);
  const [review, setReview] = useState(item?.review_required ?? false);
  const [integration, setIntegration] = useState(item?.integration_required ?? false);
  const save = useMutation({
    mutationFn: (fields: PlannedWorkFields) => item
      ? api.updatePlannedWork(projectId, item.id, fields)
      : api.createPlannedWork(projectId, { ...fields, kind }),
    onSuccess: onSaved,
  });
  const workOption = (work: PlannedWorkItem) => ({
    value: work.id,
    label: t("plannedWork.itemLabel", { kind: t(`plannedWork.kind.${work.kind}`), title: work.title }),
  });
  const parents = [
    { value: "none", label: t("plannedWork.noParent") },
    ...items.filter((work) => work.kind === PARENT_KIND[kind]).map(workOption),
  ];
  const options = items.filter((work) => work.id !== item?.id).map(workOption);
  return (
    <form className="flex flex-col gap-4" onSubmit={(event) => {
      event.preventDefault();
      if (!title.trim() || save.isPending) return;
      save.mutate({
        title: title.trim(),
        description: description.trim(),
        parent_id: parent === "none" ? null : parent,
        criteria: [...new Set(criteria.split("\n").map((criterion) => criterion.trim()).filter(Boolean))],
        dependencies,
        review_required: review,
        integration_required: integration,
      });
    }}>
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
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={review} onCheckedChange={(value) => setReview(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireReview")}</FieldLabel>
      </Field>
      <Field className="flex-row items-center gap-2">
        <Checkbox checked={integration} onCheckedChange={(value) => setIntegration(value === true)}><CheckboxIndicator /></Checkbox>
        <FieldLabel>{t("plannedWork.requireIntegration")}</FieldLabel>
      </Field>
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
      <div className="flex justify-end gap-2">
        <DialogClose disabled={save.isPending}>{t("projects.cancel")}</DialogClose>
        <Button type="submit" data-variant="solid" disabled={!title.trim() || save.isPending}>
          {t("plannedWork.save")}
        </Button>
      </div>
    </form>
  );
}
