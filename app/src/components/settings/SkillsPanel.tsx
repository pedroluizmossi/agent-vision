import { RowMenu } from "@/components/menus/ActionMenu";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, CheckIcon, DownloadIcon, PencilIcon, PlusIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type Skill, type SkillCandidate, type SkillPlace } from "@/api";
import { BrandDot } from "@/components/StatusBadge";
import { ActionButton, ActionMenuItem } from "@/components/ActionButton";
import { StoreLink } from "@/components/settings/custom";
import { useImportSkill, useSaveSkill, useSkill, useSkillCandidates, useSkillFile, useSkills } from "@/lib/connections";
import { useSystem } from "@/lib/daemon";
import { count } from "@/lib/format";
import {
  groupByOrigin,
  headerWarnings,
  isSameSource,
  originBrand,
  originLabelKey,
  parseSkillHeader,
  repeatedTargets,
  skillOrigin,
  sourceName,
  twinsOf,
  validSkillName,
} from "@/lib/skills";
import { useQueryClient } from "@tanstack/react-query";

const TEMPLATE = "---\nname: \ndescription: \n---\n\n";
const SKILL_MD = "SKILL.md";
/** Com poucas, a biblioteca inteira cabe à vista: a busca só ocuparia espaço. */
const SEARCH_FROM = 8;

/** O nome de uma origem (`claude`, `agents`...), com o plugin ou projeto quando houver. */
function useOriginLabel() {
  const { t } = useTranslation();
  return (origin: string, place?: SkillPlace, placeName?: string | null) => {
    const key = originLabelKey(origin);
    const base = key ? t(key) : origin;
    return place && place !== "user" && placeName ? `${base} · ${t(`skills.place.${place}`, { name: placeName })}` : base;
  };
}

function OriginHeading({ origin, total, id }: { origin: string; total: number; id: string }) {
  const label = useOriginLabel();
  return (
    <h4 id={id} className="text-muted-fg flex items-center gap-2 text-xs font-medium tracking-wide uppercase">
      <BrandDot brand={originBrand(origin)} />
      {label(origin)}
      <span className="font-normal normal-case">{count(total)}</span>
    </h4>
  );
}

/** A biblioteca de skills do daemon, separada por provider de origem (decisão 0013). */
export function SkillsPanel() {
  const { t } = useTranslation();
  const skills = useSkills();
  const dir = useSystem(true).data?.skills_dir;
  // Criar e importar são formulários daqui; editar e apagar são ações da skill (`SkillActionHost`).
  const [creating, setCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const list = skills.data ?? [];
  const [query, setQuery] = useState("");
  const searching = list.length >= SEARCH_FROM;
  const words = searching ? query.toLowerCase().split(/\s+/).filter(Boolean) : [];
  const shown = list.filter((skill) => {
    const text = `${skill.name} ${skill.description}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });

  return (
    <section aria-labelledby="skills-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id="skills-title" className="text-sm font-medium">{t("skills.title")}</h3>
          <p className="text-muted-fg text-sm">{t("skills.description")}</p>
          {dir && <p className="text-muted-fg text-xs break-all">{t("skills.dir", { dir })}</p>}
          <StoreLink type="guide" label={t("store.moreSkills")} />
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

      {searching && (
        <Input type="search" value={query} onChange={(e) => setQuery(e.currentTarget.value)}
          aria-label={t("skills.search")} placeholder={t("skills.search")} spellCheck={false} />
      )}
      {skills.isRefetchError && <p role="alert" className="text-failed text-sm">{skills.error.message}</p>}
      {skills.isLoadingError ? (
        <p role="alert" className="text-failed text-sm">{skills.error.message}</p>
      ) : skills.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("skills.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("skills.empty")}</p>
      ) : shown.length === 0 ? (
        <p role="status" className="text-muted-fg text-sm">{t("skills.noMatch")}</p>
      ) : (
        groupByOrigin(shown, skillOrigin).map((group) => (
          <section key={group.origin} aria-labelledby={`skills-group-${group.origin}`} className="flex flex-col gap-2">
            <OriginHeading id={`skills-group-${group.origin}`} origin={group.origin} total={group.items.length} />
            <ul aria-labelledby={`skills-group-${group.origin}`} className="flex flex-col gap-2">
              {group.items.map((s) => (
                <SkillCard key={s.name} skill={s} />
              ))}
            </ul>
          </section>
        ))
      )}

      <SkillDialog open={creating} name={null} onClose={() => setCreating(false)} />
      <ImportSkillsDialog open={importing} onClose={() => setImporting(false)} />
    </section>
  );
}

function SkillCard({ skill }: { skill: Skill }) {
  const { t } = useTranslation();
  const label = useOriginLabel();
  const save = useSaveSkill();
  const importSkill = useImportSkill();
  const [confirmUpdate, setConfirmUpdate] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A recusa do daemon aparece no cartão (o `role="alert"` abaixo), em vez de o controle só voltar sem explicação.
  const failed = (e: unknown) => setError(e instanceof Error ? e.message : t("skills.saveError"));
  const flag = (key: "everywhere" | "terminal", value: boolean) => {
    setError(null);
    void save.mutateAsync({ name: skill.name, [key]: value }).catch(failed);
  };
  const source = skill.source;
  const usedBy = [...(skill.presets ?? []), ...(skill.projects ?? []), ...(skill.workspaces ?? [])];

  const update = async () => {
    if (!source) return;
    if (skill.edited && !confirmUpdate) {
      setConfirmUpdate(true);
      return;
    }
    setError(null);
    try {
      await importSkill.mutateAsync({ origin: source.origin, name: sourceName(source), path: source.path, target: skill.name });
      setConfirmUpdate(false);
    } catch (e) {
      setError(e instanceof Error ? e.message : t("skills.saveError"));
    }
  };

  const target = { kind: "skill" as const, skill };
  const edit = t("skills.edit", { name: skill.name });
  const remove = t("skills.delete", { name: skill.name });
  return (
    <RowMenu items={<>
      <ActionMenuItem id="skill.edit" target={target}>{edit}</ActionMenuItem>
      <ActionMenuItem id="skill.delete" target={target}>{remove}</ActionMenuItem>
    </>}><li aria-label={skill.name} className="border-line flex flex-col gap-1.5 rounded-lg border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-sm font-medium">{skill.name}</span>
        {source && source.place !== "user" && source.place_name && (
          <span className="border-line text-muted-fg rounded-pill border px-2 text-xs">{t(`skills.place.${source.place}`, { name: source.place_name })}</span>
        )}
        {(skill.files?.length ?? 0) > 0 && (
          <span className="text-muted-fg text-xs">{t("skills.files", { count: skill.files?.length ?? 0 })}</span>
        )}
        {skill.edited && (
          <span title={t("skills.editedHint")} className="border-line text-muted-fg rounded-pill border px-2 text-xs">{t("skills.edited")}</span>
        )}
        <span className="ml-auto flex items-center gap-1">
          <ActionButton id="skill.edit" target={target} aria-label={edit} hint={edit}>
            <PencilIcon aria-hidden className="size-4" />
          </ActionButton>
          <ActionButton id="skill.delete" target={target} aria-label={remove} hint={remove}>
            <Trash2Icon aria-hidden className="size-4" />
          </ActionButton>
        </span>
      </div>
      {skill.description && <p className="text-muted-fg text-sm">{skill.description}</p>}

      {source?.blocked && <p className="text-failed text-sm">{t("store.blocked.skill", { reason: source.blocked })}</p>}
      {source && skill.upstream === "changed" && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <RefreshCwIcon aria-hidden className="text-primary size-4" />
          <span>{t("skills.upstreamChanged", { origin: label(source.origin, source.place, source.place_name) })}</span>
          <Button onClick={() => void update()} disabled={importSkill.isPending} className={confirmUpdate ? "text-failed" : undefined}>
            {confirmUpdate ? t("skills.updateConfirm") : t("skills.update")}
          </Button>
          {confirmUpdate && <Button onClick={() => setConfirmUpdate(false)}>{t("skills.cancel")}</Button>}
        </div>
      )}
      {source && skill.upstream === "missing" && (
        <p className="text-muted-fg text-xs break-all">{t("skills.upstreamMissing", { path: source.path })}</p>
      )}
      {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
      {usedBy.length > 0 && (
        <p className="text-muted-fg text-xs">
          {[
            (skill.presets?.length ?? 0) > 0 && t("skills.usedPresets", { names: skill.presets?.join(", ") }),
            (skill.projects?.length ?? 0) > 0 && t("skills.usedProjects", { names: skill.projects?.join(", ") }),
            (skill.workspaces?.length ?? 0) > 0 && t("skills.usedWorkspaces", { names: skill.workspaces?.join(", ") }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
      )}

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
    </li></RowMenu>
  );
}

export function SkillDialog({ open, name, onClose }: { open: boolean; name: string | null; onClose: () => void }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const detail = useSkill(open ? name : null);
  const save = useSaveSkill();
  const [newName, setNewName] = useState("");
  const [current, setCurrent] = useState(SKILL_MD);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const file = useSkillFile(open && name && current !== SKILL_MD ? name : null, current !== SKILL_MD ? current : null);
  useEffect(() => {
    if (!open) return;
    setError(null);
    setNewName(name ?? "");
    setCurrent(SKILL_MD);
    setDrafts(name ? {} : { [SKILL_MD]: TEMPLATE });
  }, [open, name]);

  const files = detail.data?.skill.files ?? [];
  const original = current === SKILL_MD ? (detail.data?.content ?? "") : (file.data?.content ?? "");
  const value = drafts[current] ?? original;
  const loading = name !== null && (current === SKILL_MD ? detail.isPending : file.isPending);
  // Sem o conteúdo lido (um binário, um arquivo grande demais), editar trocaria o arquivo por um texto que começou vazio.
  const read = current === SKILL_MD ? detail : file;
  const unreadable = name !== null && read.isLoadingError;
  const skillMd = drafts[SKILL_MD] ?? detail.data?.content ?? "";
  const target = newName.trim();
  const folder = target || name || "";
  const warnings = skillMd ? headerWarnings(skillMd, folder) : [];
  const head = parseSkillHeader(skillMd);
  const nameError = target !== "" && !validSkillName(target);

  const submit = async () => {
    setError(null);
    setSaving(true);
    try {
      if (!name) {
        await save.mutateAsync({ name: target, content: drafts[SKILL_MD] ?? "", create: true });
      } else {
        // Os outros arquivos primeiro, com o nome atual; o SKILL.md e o nome novo por último.
        for (const [path, content] of Object.entries(drafts)) {
          if (path !== SKILL_MD) await api.saveSkillFile(name, path, content);
        }
        const rename = target && target !== name ? target : undefined;
        if (rename || drafts[SKILL_MD] !== undefined) {
          await save.mutateAsync({ name, rename, content: drafts[SKILL_MD] });
        }
        void qc.invalidateQueries({ queryKey: ["skills"] });
      }
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("skills.saveError"));
    } finally {
      setSaving(false);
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
        <Field invalid={nameError ? true : undefined}>
          <FieldLabel>{t("skills.name")}</FieldLabel>
          <Input value={newName} onChange={(e) => setNewName(e.currentTarget.value)} placeholder="review-pr" spellCheck={false} />
          <FieldDescription>{name ? t("skills.renameHint") : t("skills.nameHint")}</FieldDescription>
        </Field>
        {name && files.length > 0 && (
          <Field>
            <FieldLabel>{t("skills.file")}</FieldLabel>
            <Select
              value={current}
              onValueChange={(v) => typeof v === "string" && setCurrent(v)}
              items={[SKILL_MD, ...files].map((f) => ({ value: f, label: drafts[f] !== undefined ? `${f} •` : f }))}
            >
              <SelectTrigger className="w-full justify-between font-mono text-xs"><SelectValue /></SelectTrigger>
              <SelectContent>
                {[SKILL_MD, ...files].map((f) => (
                  <SelectItem key={f} value={f} className="font-mono text-xs">{drafts[f] !== undefined ? `${f} •` : f}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>
        )}
        <Field>
          <FieldLabel>{current}</FieldLabel>
          <Textarea
            rows={14}
            value={value}
            disabled={loading || unreadable}
            placeholder={loading ? t("skills.fileLoading") : undefined}
            onChange={(e) => {
              if (loading || unreadable) return;
              const text = e.currentTarget.value;
              setDrafts((d) => ({ ...d, [current]: text }));
            }}
            className="font-mono text-xs"
            spellCheck={false}
          />
          {current === SKILL_MD && <FieldDescription>{t("skills.contentHint")}</FieldDescription>}
        </Field>
        {current === SKILL_MD && head.description && (
          <p className="text-muted-fg text-sm">
            <span className="font-medium">{t("skills.preview")}</span> {head.description}
          </p>
        )}
        {current === SKILL_MD && warnings.length > 0 && (
          <ul aria-label={t("skills.warnings")} className="flex flex-col gap-1 text-sm">
            {warnings.map((w) => (
              <li key={w} className="flex items-start gap-2">
                <AlertTriangleIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
                {t(`skills.warn.${w}`, { header: head.name, name: folder })}
              </li>
            ))}
          </ul>
        )}
        {name !== null && read.isError && <p role="alert" className="text-failed text-sm break-words">{read.error.message}</p>}
        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("skills.cancel")}</DialogClose>
          <Button
            onClick={() => void submit()} disabled={saving || nameError || skillMd.trim() === "" || target === ""}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("skills.save")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Como a candidata está em relação à biblioteca, numa frase. */
function useCandidateStatus() {
  const { t } = useTranslation();
  const label = useOriginLabel();
  return (c: SkillCandidate): string | null => {
    const from = c.library_source ? label(c.library_source.origin, c.library_source.place, c.library_source.place_name) : null;
    switch (c.status) {
      case "new":
        return null;
      case "updated":
        return t("skills.status.updated");
      case "same":
        if (!from) return t("skills.status.sameLocal");
        return isSameSource(c.library_source, c) ? t("skills.status.sameHere") : t("skills.status.sameOther", { origin: from });
      case "different":
        if (!from) return t("skills.status.differentLocal");
        if (isSameSource(c.library_source, c)) return t("skills.status.differentEdited");
        return t(c.library_edited ? "skills.status.differentOtherEdited" : "skills.status.differentOther", { origin: from });
    }
  };
}

function ImportSkillsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const label = useOriginLabel();
  const statusOf = useCandidateStatus();
  const candidates = useSkillCandidates(open);
  const importSkill = useImportSkill();
  // Pasta escolhida → nome na biblioteca.
  const [picked, setPicked] = useState<Record<string, string>>({});
  const [errors, setErrors] = useState<string[]>([]);
  useEffect(() => {
    if (open) {
      setPicked({});
      setErrors([]);
    }
  }, [open]);
  const all = candidates.data ?? [];
  const chosen = all.filter((c) => picked[c.path] !== undefined);
  const targets = chosen.map((c) => picked[c.path].trim());
  const repeated = repeatedTargets(targets);
  const invalid = targets.filter((n) => !validSkillName(n));
  const toggle = (c: SkillCandidate, on: boolean) =>
    setPicked((p) => {
      const next = { ...p };
      if (on) next[c.path] = c.status === "different" ? `${c.name}-${c.origin}` : c.name;
      else delete next[c.path];
      return next;
    });

  const run = async () => {
    const failed: string[] = [];
    for (const c of chosen) {
      const target = picked[c.path].trim();
      try {
        await importSkill.mutateAsync({ origin: c.origin, name: c.name, path: c.path, target: target === c.name ? undefined : target });
        // A que já entrou sai da escolha: numa falha adiante ela volta como "já importada", com a caixa travada.
        toggle(c, false);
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
        {candidates.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("skills.loading")}</p>}
        {candidates.isError && <p role="alert" className="text-failed text-sm">{candidates.error.message}</p>}
        {candidates.isSuccess && all.length === 0 && <p className="text-muted-fg text-sm">{t("skills.importNone")}</p>}
        {groupByOrigin(all, (c) => c.origin).map((group) => {
          const fresh = group.items.filter((c) => !c.error && (c.status === "new" || c.status === "updated"));
          return (
            <section key={group.origin} aria-labelledby={`import-group-${group.origin}`} className="flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <OriginHeading id={`import-group-${group.origin}`} origin={group.origin} total={group.items.length} />
                {fresh.length > 0 && (
                  <Button
                    className="text-xs"
                    onClick={() => setPicked((p) => Object.fromEntries([...Object.entries(p), ...fresh.map((c) => [c.path, c.name])]))}
                  >
                    {t("skills.importSelectNew")}
                  </Button>
                )}
              </div>
              <ul aria-labelledby={`import-group-${group.origin}`} className="flex flex-col gap-2">
                {group.items.map((c) => {
                  const status = statusOf(c);
                  const twins = twinsOf(c, all);
                  const checked = picked[c.path] !== undefined;
                  return (
                    <li key={c.path} className="border-line flex items-start gap-2 rounded-lg border p-2 text-sm">
                      <Checkbox
                        aria-label={`${c.name} (${label(c.origin, c.place, c.place_name)})`}
                        checked={checked}
                        disabled={c.status === "same" || !!c.error}
                        onCheckedChange={(v) => toggle(c, v === true)}
                        className="mt-0.5"
                      >
                        <CheckboxIndicator>
                          <CheckIcon aria-hidden="true" />
                        </CheckboxIndicator>
                      </Checkbox>
                      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <span className="flex flex-wrap items-center gap-x-2">
                          <span className="font-mono">{c.name}</span>
                          {c.place !== "user" && c.place_name && (
                            <span className="text-muted-fg text-xs">{t(`skills.place.${c.place}`, { name: c.place_name })}</span>
                          )}
                          {c.files > 0 && <span className="text-muted-fg text-xs">{t("skills.files", { count: c.files })}</span>}
                        </span>
                        {c.description && <span className="text-muted-fg line-clamp-2 text-xs">{c.description}</span>}
                        {c.error && <span className="text-failed text-xs">{t("skills.cannotImport", { reason: c.error })}</span>}
                        {status && (
                          <span className={c.status === "updated" ? "text-primary text-xs" : "text-muted-fg text-xs"}>{status}</span>
                        )}
                        {twins.length > 0 && (
                          <span className="text-muted-fg text-xs">
                            {t("skills.twins", {
                              list: twins
                                .map((w) =>
                                  t(w.identical ? "skills.twinSame" : "skills.twinDiff", {
                                    origin: label(w.candidate.origin, w.candidate.place, w.candidate.place_name),
                                  }),
                                )
                                .join(", "),
                            })}
                          </span>
                        )}
                        {checked && c.status === "different" && (
                          <Field className="mt-1">
                            <FieldLabel className="text-xs">{t("skills.target")}</FieldLabel>
                            <Input
                              value={picked[c.path]}
                              onChange={(e) => {
                                const text = e.currentTarget.value;
                                setPicked((p) => ({ ...p, [c.path]: text }));
                              }}
                              spellCheck={false}
                              className="font-mono text-xs"
                            />
                            <FieldDescription className="text-xs">{t("skills.targetHint", { name: c.name })}</FieldDescription>
                          </Field>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          );
        })}
        {repeated.length > 0 && <p role="alert" className="text-failed text-sm">{t("skills.repeated", { names: repeated.join(", ") })}</p>}
        {invalid.length > 0 && <p role="alert" className="text-failed text-sm">{t("skills.invalidTarget", { names: invalid.join(", ") })}</p>}
        {errors.map((e) => (
          <p key={e} role="alert" className="text-failed text-sm break-words">{e}</p>
        ))}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("skills.cancel")}</DialogClose>
          <Button
            onClick={() => void run()} disabled={importSkill.isPending || chosen.length === 0 || repeated.length > 0 || invalid.length > 0}
            className="bg-primary text-primary-fg border-primary"
          >
            {t("skills.importPicked", { count: chosen.length })}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
