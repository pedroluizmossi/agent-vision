import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { useProjects, useTask, useTasks } from "@/lib/daemon";
import { runAction } from "@/lib/actions";
import type { PluginBlock, PluginInput, PluginInteraction } from "@/api";
import { StatusBadge } from "./StatusBadge";
import { defineControl } from "@/lib/control-actions";

const prepareAction = defineControl("pluginControls.prepare", "plugins.prepare");
const moreTasksAction = defineControl("pluginControls.moreTasks", "plugins.moreTasks");


type Control<T> = {
  block: Extract<PluginBlock, { type: T }>;
  busy: boolean;
  send: (input: PluginInteraction) => void;
};

export function PluginSearch({ block, busy, send }: Control<"search">) {
  const [value, setValue] = useState(block.value);
  const last = useRef(block.value);
  const latest = useRef(send);
  latest.current = send;
  useEffect(() => {
    if (busy || value === last.current) return;
    const timer = setTimeout(() => {
      last.current = value;
      latest.current({ id: block.id, values: { query: value } });
    }, 220);
    return () => clearTimeout(timer);
  }, [value, busy, block.id]);
  return <Input type="search" aria-label={block.label} placeholder={block.label} maxLength={256}
    value={value} onChange={(e) => setValue(e.currentTarget.value)} />;
}

export function PluginDelegate({ block, busy, send, dismiss }: Control<"delegate"> & { dismiss?: () => void }) {
  const { t } = useTranslation();
  const { data: projects } = useProjects();
  return <div className="grid justify-items-start gap-2">
    <p className="text-muted-fg">{t("plugins.shareTask")}</p>
    <Button {...prepareAction.button(() => {
      dismiss?.();
      runAction("tasks.delegate", {
        kind: "prefill", prompt: block.prompt, autonomy: "read_only",
        cwd: projects?.find((p) => p.id === block.project)?.path ?? "",
        onSubmitted: (task: string) => send({ id: block.id, values: { task } }),
      });
    }, { disabled: busy || !projects?.length })}>{t("plugins.prepare")}</Button>
  </div>;
}

export function PluginTaskLink({ id, dismiss }: { id: string; dismiss?: () => void }) {
  const { data } = useTask(id);
  return <Link to="/tasks/$taskId" params={{ taskId: id }} onClick={dismiss}
    className="inline-flex items-center gap-2 text-xs text-primary underline">
    {id.slice(0, 8)} {data && <StatusBadge status={data.status} />}
  </Link>;
}

export function PluginProject({ id }: { id: string }) {
  const { data } = useProjects();
  return <span className="text-xs text-muted-fg">{data?.find((p) => p.id === id)?.name ?? id.slice(0, 8)}</span>;
}

function Reference({ field, busy }: { field: PluginInput; busy: boolean }) {
  const { t } = useTranslation();
  const tasks = useTasks(field.kind === "task");
  const projects = useProjects();
  const choices = field.kind === "project"
    ? (projects.data ?? []).map((p) => ({ value: p.id, label: p.name }))
    : (tasks.data ?? []).map((task) => ({ value: task.id, label: task.id.slice(0, 8) + " · " + (task.title || task.prompt).slice(0, 80) }));
  if (field.value && !choices.some((o) => o.value === field.value)) choices.push({ value: field.value, label: field.value });
  if (!field.required) choices.unshift({ value: "", label: t("plugins.noLink") });
  return <div className="grid gap-1">
    <Select name={field.id} required={field.required} disabled={busy} defaultValue={field.value || null} items={choices}>
      <SelectTrigger aria-label={field.label}><SelectValue placeholder={t("plugins.choose")} /></SelectTrigger>
      <SelectContent>{choices.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}</SelectContent>
    </Select>
    {field.kind === "task" && tasks.hasNextPage && <Button type="button"
      {...moreTasksAction.button(() => void tasks.fetchNextPage(), { disabled: tasks.isFetchingNextPage })}>{t("plugins.moreTasks")}</Button>}
    <span className="text-xs text-muted-fg">{t("plugins.shareReference")}</span>
  </div>;
}

export function PluginField({ field, busy }: { field: PluginInput; busy: boolean }) {
  const { t } = useTranslation();
  const props = { name: field.id, required: field.required, disabled: busy, "aria-label": field.label };
  switch (field.kind) {
    case "project":
    case "task":
      return <Reference field={field} busy={busy} />;
    case "textarea":
      return <Textarea {...props} rows={4} defaultValue={field.value} maxLength={1024} />;
    case "select":
      return <Select {...props} defaultValue={field.value || null}
        items={(field.options ?? []).map((o) => ({ value: o.id, label: o.label }))}>
        <SelectTrigger aria-label={field.label} className="justify-between"><SelectValue placeholder={t("plugins.choose")} /></SelectTrigger>
        <SelectContent>{field.options?.map((o) => <SelectItem key={o.id} value={o.id}>{o.label}</SelectItem>)}</SelectContent>
      </Select>;
    default:
      return <Input {...props} type={field.kind ?? "text"} placeholder={field.label} defaultValue={field.value ?? ""} maxLength={1024} />;
  }
}
