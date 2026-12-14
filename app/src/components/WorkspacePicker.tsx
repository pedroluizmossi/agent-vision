import { useCallback, useState, type ReactNode } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { CheckIcon, ChevronDownIcon, LayersIcon, PencilIcon, PlusIcon } from "lucide-react";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { api, type Project, type ProjectDefaults, type Workspace } from "@/api";
import { invalidateProjects } from "@/lib/daemon/projects";
import { useProjects } from "@/lib/daemon";
import { setProjectScope, useScope, useWorkspaces, type ProjectScope } from "@/lib/workspaces";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { ConnectionChoices, SkillChoices } from "./ToolChoices";
import { ProjectDefaultsForm } from "./ProjectDefaultsForm";

function Choice({ label, value, items, change }: {
  label: string; value: string; items: { value: string; label: string }[]; change: (value: string) => void;
}) {
  return (
    <Select items={items} value={value} onValueChange={v => { if (v) change(v); }}>
      <SelectTrigger aria-label={label} className="min-w-0 flex-1 justify-between text-xs">
        <SelectValue className="min-w-0 truncate" />
      </SelectTrigger>
      <SelectContent>{items.map(item => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
    </Select>
  );
}

function Toggle({ checked, onChange, children }: { checked: boolean; onChange: (value: boolean) => void; children: ReactNode }) {
  return (
    <label className="flex min-w-0 items-center gap-2 text-sm">
      <Checkbox checked={checked} onCheckedChange={value => onChange(value === true)}>
        <CheckboxIndicator><CheckIcon aria-hidden className="size-3" /></CheckboxIndicator>
      </Checkbox>
      {children}
    </label>
  );
}

export function WorkspacePicker({ disabled }: { disabled?: boolean }) {
  const { t } = useTranslation();
  const { spaces, scope } = useScope();
  const [edit, setEdit] = useState<Workspace | "new" | null>(null);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const current = spaces.find(w => scope === `workspace:${w.id}`);
  const items = [
    { value: "all", label: t("ws.all"), count: null },
    ...spaces.map(w => ({ value: `workspace:${w.id}`, label: w.name, count: w.projects.length })),
    { value: "unassigned", label: t("ws.unassigned"), count: null },
    { value: "none", label: t("ws.outside"), count: null },
  ];
  const label = items.find(item => item.value === scope)?.label ?? t("ws.missing");
  const visible = items.filter(item => item.label.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()));
  const changeOpen = (next: boolean) => {
    setOpen(next);
    if (!next) setSearch("");
  };
  const row = "w-full justify-start gap-2 border-transparent bg-transparent px-2 shadow-none";
  return (
    <>
      <Popover open={open} onOpenChange={changeOpen}>
        <PopoverTrigger aria-label={`${t("ws.scope")} · ${label}`} title={label}
          className="max-w-44 gap-2 border-transparent bg-muted px-2 shadow-none 2xl:max-w-60">
          <LayersIcon aria-hidden className="text-muted-fg shrink-0" />
          <span className="truncate max-sm:sr-only">{label}</span>
          <ChevronDownIcon aria-hidden className="text-muted-fg shrink-0" />
        </PopoverTrigger>
        <PopoverContent className="flex w-72 max-w-[90vw] flex-col gap-2">
          <PopoverTitle>{t("ws.scope")}</PopoverTitle>
          <Input type="search" aria-label={t("ws.find")} placeholder={t("ws.find")} value={search}
            onChange={event => setSearch(event.target.value)} />
          <div className="max-h-[40vh] overflow-y-auto">
            {visible.map(item => (
              <Button key={item.value} aria-label={item.count === null ? item.label : `${item.label} ${item.count}`} className={row + " aria-pressed:bg-muted"} aria-pressed={item.value === scope}
                onClick={() => { setProjectScope(item.value as ProjectScope); changeOpen(false); }}>
                <CheckIcon aria-hidden className={item.value === scope ? "shrink-0" : "invisible shrink-0"} />
                <span className="truncate">{item.label}</span>
                {item.count !== null && <span className="text-muted-fg ml-auto tabular-nums">{item.count}</span>}
              </Button>
            ))}
            {!visible.length && <p role="status" className="text-muted-fg p-2 text-sm">{t("ws.noMatches")}</p>}
          </div>
          <div className="border-line border-t pt-2">
            {current && <Button className={row} disabled={disabled} onClick={() => { changeOpen(false); setEdit(current); }}>
              <PencilIcon aria-hidden />{t("ws.edit")}
            </Button>}
            <Button className={row} disabled={disabled} onClick={() => { changeOpen(false); setEdit("new"); }}>
              <PlusIcon aria-hidden />{t("ws.new")}
            </Button>
          </div>
        </PopoverContent>
      </Popover>
      {edit && <WorkspaceEditor initial={edit === "new" ? undefined : edit} close={() => setEdit(null)} />}
    </>
  );
}

function WorkspaceEditor({ initial, close }: { initial?: Workspace; close: () => void }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const projects = useProjects().data ?? [];
  const [search, setSearch] = useState("");
  const query = search.trim().toLocaleLowerCase();
  const visible = projects.filter(p => [p.name, p.path].some(value => value.toLocaleLowerCase().includes(query)));
  const [draft, setDraft] = useState<Partial<Workspace>>(initial ?? { name: "", projects: [] });
  const [confirm, setConfirm] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const updateDefaults = useCallback((defaults: ProjectDefaults, invalid: boolean) => {
    setDraft(previous => ({ ...previous, defaults }));
    setInvalid(invalid);
  }, []);
  const selected = draft.projects ?? [];
  const patch = (change: Partial<Workspace>) => setDraft(previous => ({ ...previous, ...change }));
  const save = useMutation({
    mutationFn: async (remove: boolean) => {
      if (remove && initial) { await api.deleteWorkspace(initial.id); return null; }
      return api.saveWorkspace(draft);
    },
    onSuccess: async result => {
      await invalidateProjects(qc);
      setProjectScope(result ? `workspace:${result.id}` : "all");
      close();
    },
  });
  return (
    <Dialog open onOpenChange={open => { if (!open && !save.isPending) close(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md flex h-[min(40rem,90vh)] flex-col gap-4">
        <DialogTitle className="text-lg font-semibold">{t(initial ? "ws.edit" : "ws.new")}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm">{t("ws.hint")}</DialogDescription>
        <Tabs defaultValue="projects" className="flex min-h-0 flex-1 flex-col gap-3">
          <TabsList aria-label={t("ws.scope")}>
            <TabsTab value="projects">{t("sidebar.projects")}</TabsTab>
            <TabsTab value="defaults">{t("ws.settings")}</TabsTab>
            <TabsTab value="tools">{t("ws.resources")}</TabsTab>
          </TabsList>
          <TabsPanel value="projects" keepMounted className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-1">
            <Field><FieldLabel>{t("ws.name")}</FieldLabel>
              <Input value={draft.name ?? ""} maxLength={100} onValueChange={name => patch({ name })} />
            </Field>
            <fieldset className="border-line flex min-h-32 flex-1 flex-col gap-2 overflow-y-auto rounded-md border p-3">
              <legend>{t("sidebar.projects")}</legend>
              <div className="bg-bg sticky top-0 z-10 flex items-center gap-2">
                <Input className="min-w-0 flex-1" type="search" value={search} onValueChange={setSearch}
                  aria-label={t("ws.search")} placeholder={t("ws.search")} />
                <span className="text-muted-fg text-xs">{t("ws.selected", { total: selected.length })}</span>
              </div>
              {!visible.length && <p className="text-muted-fg text-sm">{t("ws.empty")}</p>}
              {visible.map(p => (
                <Toggle key={p.id} checked={selected.includes(p.id)}
                  onChange={on => patch({ projects: on ? [...selected, p.id] : selected.filter(id => id !== p.id) })}>
                  <span className="truncate" title={p.path}>{p.name} <span className="text-muted-fg text-xs">{p.path}</span></span>
                </Toggle>
              ))}
            </fieldset>
            {initial?.primary_for.some(id => !selected.includes(id)) && <p role="status">{t("ws.unlink")}</p>}
          </TabsPanel>
          <TabsPanel value="defaults" keepMounted className="flex min-h-0 flex-col gap-4 overflow-y-auto p-1">
            <label className="flex flex-col gap-1 text-sm">{t("ws.instructions")}
              <textarea className="border-line bg-bg min-h-24 rounded-md border p-2" maxLength={20000}
                value={draft.instructions ?? ""} onChange={e => patch({ instructions: e.target.value })} />
            </label>
            <Toggle checked={!!draft.paused} onChange={paused => patch({ paused })}>{t("ws.pause")}</Toggle>
            <Toggle checked={!!draft.local_summaries} onChange={local_summaries => patch({ local_summaries })}>{t("ws.local")}</Toggle>
            <ProjectDefaultsForm project={{ id: "workspace", defaults: initial?.defaults }} onDraft={updateDefaults} />
          </TabsPanel>
          <TabsPanel value="tools" className="flex min-h-0 flex-col gap-4 overflow-y-auto p-1">
            <ConnectionChoices selected={draft.connections ?? []} onChange={connections => patch({ connections })} hint={t("ws.tools")} />
            <SkillChoices selected={draft.skills ?? []} onChange={skills => patch({ skills })} hint={t("ws.tools")} />
          </TabsPanel>
        </Tabs>
        {invalid && <p role="alert" className="text-failed text-sm">{t("ws.invalid")}</p>}
        {save.error && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
        {confirm && <p role="alert" className="text-sm">{t("ws.deleteHint")}</p>}
        <div className="flex items-center gap-2">
          {initial && <Button className="text-failed" disabled={save.isPending} onClick={() => confirm ? save.mutate(true) : setConfirm(true)}>
            {t(confirm ? "ws.confirm" : "ws.delete")}
          </Button>}
          <DialogClose className="ml-auto" disabled={save.isPending}>{t("projects.cancel")}</DialogClose>
          {!confirm && <Button className="bg-primary text-primary-fg" disabled={invalid || !draft.name?.trim() || save.isPending}
            onClick={() => save.mutate(false)}>{t("ws.save")}</Button>}
        </div>
      </DialogContent>
    </Dialog>
  );
}

export function WorkspaceSource({ project }: { project: Project }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const spaces = useWorkspaces().data?.filter(w => w.projects.includes(project.id)) ?? [];
  const current = spaces.find(w => w.primary_for.includes(project.id));
  const update = useMutation({
    mutationFn: (value: string) => api.workspaceSource(project.id, value === "none" ? null : value),
    onSuccess: () => invalidateProjects(qc),
  });
  if (!spaces.length) return null;
  return (
    <section className="flex flex-col gap-2 text-sm">
      <h2 className="font-medium">{t("ws.source")}</h2>
      <Choice label={t("ws.source")} value={current?.id ?? "none"} change={value => update.mutate(value)}
        items={[{ value: "none", label: t("ws.only") }, ...spaces.map(w => ({ value: w.id, label: w.name }))]} />
      {current && <p className="text-muted-fg">{t("ws.inherited", { name: current.name })}</p>}
      {spaces.filter(w => w.paused || w.local_summaries || w.defaults.max_daily_cost).map(w =>
        <p key={w.id}>{w.name} · {[w.paused && t("ws.pause"), w.local_summaries && t("ws.local"),
          w.defaults.max_daily_cost && t("projectDefaults.dailyCap")].filter(Boolean).join(" · ")}</p>)}
      {update.error && <p role="alert" className="text-failed">{update.error.message}</p>}
    </section>
  );
}
