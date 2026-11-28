import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, DownloadIcon, PencilIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Skill, SkillCandidate } from "@/api";
import { useDeleteSkill, useImportSkill, useSaveSkill, useSkill, useSkillCandidates, useSkills } from "@/lib/connections";
import { useSystem } from "@/lib/daemon";

const TEMPLATE = "---\nname: \ndescription: \n---\n\n";

/** A biblioteca de skills do daemon: valem nas três CLIs, pelas tarefas e pelo terminal (decisão 0013). */
export function SkillsPanel() {
  const { t } = useTranslation();
  const skills = useSkills();
  const dir = useSystem(true).data?.skills_dir;
  const [editing, setEditing] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const list = skills.data ?? [];

  return (
    <section aria-labelledby="skills-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="skills-title" className="text-sm font-medium">{t("skills.title")}</h3>
          <p className="text-muted-fg text-sm">{t("skills.description")}</p>
          {dir && <p className="text-muted-fg text-xs break-all">{t("skills.dir", { dir })}</p>}
        </div>
        <div className="flex shrink-0 gap-2">
          <Button onClick={() => setImporting(true)}>
            <DownloadIcon aria-hidden className="size-4" /> {t("skills.import")}
          </Button>
          <Button onClick={() => setCreating(true)} className="bg-primary text-primary-fg border-primary">
            <PlusIcon aria-hidden className="size-4" /> {t("skills.new")}
          </Button>
        </div>
      </div>

      {skills.isError ? (
        <p role="alert" className="text-failed text-sm">{skills.error.message}</p>
      ) : skills.isPending ? (
        <p role="status" className="text-muted-fg text-sm">{t("skills.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("skills.empty")}</p>
      ) : (
        <ul aria-label={t("skills.list")} className="flex flex-col gap-2">
          {list.map((s) => (
            <SkillCard key={s.name} skill={s} onEdit={() => setEditing(s.name)} />
          ))}
        </ul>
      )}

      <SkillDialog open={creating || editing !== null} name={editing} onClose={() => { setCreating(false); setEditing(null); }} />
      <ImportSkillsDialog open={importing} onClose={() => setImporting(false)} />
    </section>
  );
}

function SkillCard({ skill, onEdit }: { skill: Skill; onEdit: () => void }) {
  const { t } = useTranslation();
  const save = useSaveSkill();
  const remove = useDeleteSkill();
  const [confirming, setConfirming] = useState(false);
  const flag = (key: "everywhere" | "terminal", value: boolean) => void save.mutateAsync({ name: skill.name, [key]: value }).catch(() => {});
  return (
    <li aria-label={skill.name} className="border-line flex flex-col gap-1.5 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-sm font-medium">{skill.name}</span>
        {(skill.files?.length ?? 0) > 0 && (
          <span className="text-muted-fg text-xs">{t("skills.files", { count: skill.files?.length ?? 0 })}</span>
        )}
        <span className="ml-auto flex items-center gap-1">
          <Button aria-label={t("skills.edit", { name: skill.name })} title={t("skills.edit", { name: skill.name })} onClick={onEdit}>
            <PencilIcon aria-hidden className="size-4" />
          </Button>
          {confirming ? (
            <Button onClick={() => void remove.mutateAsync(skill.name).catch(() => setConfirming(false))} className="text-failed">
              {t("skills.confirmDelete")}
            </Button>
          ) : (
            <Button aria-label={t("skills.delete", { name: skill.name })} title={t("skills.delete", { name: skill.name })} onClick={() => setConfirming(true)}>
              <Trash2Icon aria-hidden className="size-4" />
            </Button>
          )}
        </span>
      </div>
      {skill.description && <p className="text-muted-fg text-sm">{skill.description}</p>}
      <div className="flex flex-wrap gap-4 text-sm">
        <label className="flex items-center gap-2">
          <Switch aria-label={t("skills.everywhereFor", { name: skill.name })} checked={skill.everywhere} onCheckedChange={(v) => flag("everywhere", v)}>
            <SwitchThumb />
          </Switch>
          {t("skills.everywhere")}
        </label>
        <label className="flex items-center gap-2">
          <Switch aria-label={t("skills.terminalFor", { name: skill.name })} checked={skill.terminal} onCheckedChange={(v) => flag("terminal", v)}>
            <SwitchThumb />
          </Switch>
          {t("skills.terminal")}
        </label>
      </div>
    </li>
  );
}

function SkillDialog({ open, name, onClose }: { open: boolean; name: string | null; onClose: () => void }) {
  const { t } = useTranslation();
  const detail = useSkill(open ? name : null);
  const save = useSaveSkill();
  const [newName, setNewName] = useState("");
  const [content, setContent] = useState(TEMPLATE);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    setError(null);
    setNewName("");
    setContent(name ? (detail.data?.content ?? "") : TEMPLATE);
    // O conteúdo chega depois de abrir; troca quando ele vem.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, name, detail.data?.content]);

  const submit = async () => {
    setError(null);
    try {
      await save.mutateAsync(name ? { name, content } : { name: newName.trim(), content, create: true });
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("skills.saveError"));
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-md max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{name ? t("skills.editTitle", { name }) : t("skills.newTitle")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("skills.dialogDescription")}</DialogDescription>
        </div>
        {!name && (
          <Field>
            <FieldLabel>{t("skills.name")}</FieldLabel>
            <Input value={newName} onChange={(e) => setNewName(e.currentTarget.value)} placeholder="revisar-pr" spellCheck={false} />
            <FieldDescription>{t("skills.nameHint")}</FieldDescription>
          </Field>
        )}
        <Field>
          <FieldLabel>SKILL.md</FieldLabel>
          <Textarea rows={14} value={content} onChange={(e) => setContent(e.currentTarget.value)} className="font-mono text-xs" spellCheck={false} />
          <FieldDescription>{t("skills.contentHint")}</FieldDescription>
        </Field>
        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("skills.cancel")}</DialogClose>
          <Button
            onClick={() => void submit()}
            disabled={save.isPending || content.trim() === "" || (!name && newName.trim() === "")}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("skills.save")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function ImportSkillsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const candidates = useSkillCandidates(open);
  const importSkill = useImportSkill();
  const [picked, setPicked] = useState<string[]>([]);
  const [errors, setErrors] = useState<string[]>([]);
  useEffect(() => {
    if (open) {
      setPicked([]);
      setErrors([]);
    }
  }, [open]);
  const key = (c: SkillCandidate) => `${c.origin}:${c.name}`;
  const run = async () => {
    const failed: string[] = [];
    const done = new Set<string>();
    for (const c of (candidates.data ?? []).filter((c) => picked.includes(key(c)))) {
      if (done.has(c.name)) continue;
      done.add(c.name);
      try {
        await importSkill.mutateAsync({ origin: c.origin, name: c.name });
      } catch (e) {
        failed.push(`${c.name}: ${e instanceof Error ? e.message : ""}`);
      }
    }
    setErrors(failed);
    if (failed.length === 0) onClose();
  };
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-md max-h-[calc(100dvh-2rem)] gap-4 overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("skills.importTitle")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("skills.importDescription")}</DialogDescription>
        </div>
        {candidates.isError && <p role="alert" className="text-failed text-sm">{candidates.error.message}</p>}
        {candidates.isSuccess && candidates.data.length === 0 && <p className="text-muted-fg text-sm">{t("skills.importNone")}</p>}
        <ul aria-label={t("skills.importList")} className="flex flex-col gap-2">
          {(candidates.data ?? []).map((c) => (
            <li key={key(c)} className="border-line flex items-start gap-2 rounded-lg border p-2 text-sm">
              <Checkbox
                aria-label={`${c.name} (${c.origin})`}
                checked={picked.includes(key(c))}
                disabled={c.exists}
                onCheckedChange={(v) => setPicked((p) => (v === true ? [...p, key(c)] : p.filter((x) => x !== key(c))))}
                className="mt-0.5"
              >
                <CheckboxIndicator>
                  <CheckIcon aria-hidden="true" />
                </CheckboxIndicator>
              </Checkbox>
              <div className="flex min-w-0 flex-col gap-0.5">
                <span>
                  <span className="font-mono">{c.name}</span>
                  <span className="text-muted-fg text-xs"> · {c.origin}</span>
                </span>
                {c.description && <span className="text-muted-fg line-clamp-2 text-xs">{c.description}</span>}
                {c.exists && <span className="text-muted-fg text-xs">{t("skills.importExists")}</span>}
              </div>
            </li>
          ))}
        </ul>
        {errors.map((e) => (
          <p key={e} role="alert" className="text-failed text-sm break-words">{e}</p>
        ))}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("skills.cancel")}</DialogClose>
          <Button disabled={importSkill.isPending || picked.length === 0} onClick={() => void run()} className="bg-primary text-primary-fg border-primary">
            {t("skills.importPicked", { count: picked.length })}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
