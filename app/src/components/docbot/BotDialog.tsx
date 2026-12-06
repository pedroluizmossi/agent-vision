import { useEffect, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { PlusIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Autonomy, Bot, BotInput, BotLinkInput, LinkEdit, PublishWhen } from "@/api";
import { useProjects, usePresets, useSaveBot } from "@/lib/daemon";
import {
  MAX_GLOBS,
  MAX_LINKS,
  botInputOf,
  botProblems,
  emptyLink,
  formatGlobs,
  parseGlobs,
  type BotProblem,
  type LinkField,
} from "@/lib/docbot";

const NONE = "none";
const EDITS: readonly LinkEdit[] = ["off", "propose", "allowed"];
const CEILINGS: readonly Autonomy[] = ["read_only", "edit"];
const PUBLISH: readonly PublishWhen[] = ["immediately", "on_source_merge", "on_source_release"];

/** Um vínculo como o formulário guarda: as listas de padrões ficam no texto digitado, uma por linha. */
type LinkDraft = Omit<BotLinkInput, "read" | "surface"> & { key: string; read: string; surface: string };
type Draft = Omit<BotInput, "links"> & { links: LinkDraft[] };

let nextKey = 0;
const linkDraft = (link: BotLinkInput): LinkDraft => ({
  ...link,
  key: link.id ?? `novo-${++nextKey}`,
  read: formatGlobs(link.read),
  surface: formatGlobs(link.surface),
});

function draftOf(bot: Bot | null): Draft {
  const input = botInputOf(bot);
  return { ...input, links: input.links.map(linkDraft) };
}

function inputOf(draft: Draft): BotInput {
  return {
    name: draft.name.trim(),
    analyst_preset_id: draft.analyst_preset_id,
    editor_preset_id: draft.editor_preset_id,
    paused: draft.paused,
    links: draft.links.map(({ key: _key, read, surface, ...link }) => ({
      ...link,
      role: link.role.trim(),
      instructions: link.instructions.trim(),
      read: parseGlobs(read),
      surface: parseGlobs(surface),
    })),
  };
}

/**
 * Cria ou muda um bot: os presets do analista e do editor, a pausa e os vínculos entre projetos. Os padrões
 * são conferidos aqui com a regra do daemon, que confere de novo ao salvar.
 */
export function BotDialog({ open, editing, others, onClose }: {
  open: boolean;
  editing: Bot | null;
  /** Nomes dos outros bots, para avisar o nome repetido antes de salvar. */
  others: readonly string[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const save = useSaveBot();
  const projects = useProjects();
  const presets = usePresets();
  const [draft, setDraft] = useState<Draft>(() => draftOf(editing));
  const [error, setError] = useState<string | null>(null);
  const [tried, setTried] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDraft(draftOf(editing));
    setError(null);
    setTried(false);
    // Só a abertura (ou outro bot) reinicia o formulário.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, editing?.id]);

  const input = inputOf(draft);
  const problems = botProblems(input, others);
  const set = <K extends keyof Draft>(key: K, value: Draft[K]) => setDraft((d) => ({ ...d, [key]: value }));
  const setLink = (key: string, patch: Partial<LinkDraft>) =>
    setDraft((d) => ({ ...d, links: d.links.map((l) => (l.key === key ? { ...l, ...patch } : l)) }));

  const presetItems = [
    { value: NONE, label: t("docbot.bot.noPreset") },
    ...(presets.data ?? []).map((p) => ({ value: p.id, label: p.name })),
  ];
  const projectItems = (projects.data ?? []).map((p) => ({ value: p.id, label: p.name }));

  const submit = async () => {
    setTried(true);
    setError(null);
    if (problems.length > 0) return;
    try {
      await save.mutateAsync({ id: editing?.id ?? null, input });
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("docbot.bot.saveError"));
    }
  };

  const nameProblem = problems.find((p) => p.kind === "name" || p.kind === "nameTaken");

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-lg gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">
            {editing ? t("docbot.bot.editTitle", { name: editing.name }) : t("docbot.bot.newTitle")}
          </DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("docbot.bot.dialogDescription")}</DialogDescription>
        </div>

        <div className="grid gap-3 sm:grid-cols-3">
          <Field invalid={tried && nameProblem ? true : undefined}>
            <FieldLabel>{t("docbot.bot.name")}</FieldLabel>
            <Input value={draft.name} onChange={(e) => set("name", e.currentTarget.value)} placeholder={t("docbot.bot.namePlaceholder")} autoComplete="off" />
            {tried && nameProblem && <FieldDescription className="text-failed">{problemText(t, nameProblem)}</FieldDescription>}
          </Field>
          <PresetField
            label={t("docbot.bot.analyst")}
            hint={t("docbot.bot.analystHint")}
            items={presetItems}
            value={draft.analyst_preset_id ?? NONE}
            onChange={(v) => set("analyst_preset_id", v === NONE ? undefined : v)}
          />
          <PresetField
            label={t("docbot.bot.editor")}
            hint={t("docbot.bot.editorHint")}
            items={presetItems}
            value={draft.editor_preset_id ?? NONE}
            onChange={(v) => set("editor_preset_id", v === NONE ? undefined : v)}
          />
        </div>

        <Field>
          <div className="flex items-start justify-between gap-4">
            <div className="flex min-w-0 flex-col gap-0.5">
              <FieldLabel>{t("docbot.bot.paused")}</FieldLabel>
              <FieldDescription>{t("docbot.bot.pausedHint")}</FieldDescription>
            </div>
            <Switch checked={draft.paused ?? false} onCheckedChange={(v) => set("paused", v)}>
              <SwitchThumb />
            </Switch>
          </div>
        </Field>

        <section aria-labelledby="bot-links" className="flex flex-col gap-3">
          <div className="flex flex-wrap items-end justify-between gap-2">
            <div className="flex min-w-0 flex-col gap-0.5">
              <h3 id="bot-links" className="text-sm font-medium">{t("docbot.link.title")}</h3>
              <p className="text-muted-fg text-xs">{t("docbot.link.hint")}</p>
            </div>
            <Button
              disabled={draft.links.length >= MAX_LINKS}
              onClick={() => set("links", [...draft.links, linkDraft(emptyLink())])}
            >
              <PlusIcon aria-hidden className="size-4" /> <span>{t("docbot.link.add")}</span>
            </Button>
          </div>
          {draft.links.length === 0 && <p className="text-muted-fg text-sm">{t("docbot.link.empty")}</p>}
          {draft.links.map((link, index) => (
            <LinkEditor
              key={link.key}
              index={index}
              link={link}
              projects={projectItems}
              problems={tried ? problems.filter((p) => "link" in p && p.link === index) : liveGlobProblems(problems, index)}
              onChange={(patch) => setLink(link.key, patch)}
              onRemove={() => set("links", draft.links.filter((l) => l.key !== link.key))}
            />
          ))}
          {tried && problems.some((p) => p.kind === "tooManyLinks") && (
            <p role="alert" className="text-failed text-sm">{t("docbot.problem.tooManyLinks", { max: MAX_LINKS })}</p>
          )}
        </section>

        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("docbot.cancel")}</DialogClose>
          <Button onClick={() => void submit()} disabled={save.isPending} className="bg-primary text-primary-fg border-primary">
            {t("docbot.bot.save")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** Enquanto digita, só o padrão inválido aparece; o resto espera o Salvar. */
const liveGlobProblems = (problems: BotProblem[], index: number) =>
  problems.filter((p) => (p.kind === "glob" || p.kind === "tooManyGlobs") && p.link === index);

function problemText(t: TFunction, problem: BotProblem): string {
  switch (problem.kind) {
    case "glob":
      return t(`docbot.glob.${problem.error}`, { pattern: problem.pattern });
    case "tooManyGlobs":
      return t("docbot.problem.tooManyGlobs", { max: MAX_GLOBS });
    case "tooManyLinks":
      return t("docbot.problem.tooManyLinks", { max: MAX_LINKS });
    default:
      return t(`docbot.problem.${problem.kind}`);
  }
}

function PresetField({ label, hint, items, value, onChange }: {
  label: string;
  hint: string;
  items: { value: string; label: string }[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} items={items} onValueChange={(v) => typeof v === "string" && onChange(v)}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
      <FieldDescription>{hint}</FieldDescription>
    </Field>
  );
}

function LinkEditor({ index, link, projects, problems, onChange, onRemove }: {
  index: number;
  link: LinkDraft;
  projects: { value: string; label: string }[];
  problems: BotProblem[];
  onChange: (patch: Partial<LinkDraft>) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const general = problems.filter((p) => p.kind === "linkProjects" || p.kind === "linkRepeated" || p.kind === "linkCeiling");
  const fieldProblems = (field: LinkField) =>
    problems.filter((p): p is Extract<BotProblem, { field: LinkField }> => "field" in p && p.field === field);
  const legend = t("docbot.link.legend", { n: index + 1 });

  return (
    <FieldSet className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex items-center justify-between gap-2">
        <FieldLegend className="text-sm font-medium">{legend}</FieldLegend>
        <Button aria-label={t("docbot.link.remove", { n: index + 1 })} title={t("docbot.link.remove", { n: index + 1 })} onClick={onRemove}>
          <Trash2Icon aria-hidden className="size-4" />
        </Button>
      </div>
      <div className="grid gap-3 sm:grid-cols-3">
        <ProjectField label={t("docbot.link.from")} hint={t("docbot.link.fromHint")} items={projects} value={link.from_project}
          onChange={(v) => onChange({ from_project: v })} />
        <ProjectField label={t("docbot.link.to")} hint={t("docbot.link.toHint")} items={projects} value={link.to_project}
          onChange={(v) => onChange({ to_project: v })} />
        <Field>
          <FieldLabel>{t("docbot.link.role")}</FieldLabel>
          <Input value={link.role} onChange={(e) => onChange({ role: e.currentTarget.value })} placeholder={t("docbot.link.rolePlaceholder")} autoComplete="off" />
          <FieldDescription>{t("docbot.link.roleHint")}</FieldDescription>
        </Field>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <GlobField
          label={t("docbot.link.read")}
          hint={t("docbot.link.readHint")}
          placeholder={"content/**/*.md\ncontent/**/*.mdx"}
          value={link.read}
          problems={fieldProblems("read")}
          onChange={(read) => onChange({ read })}
        />
        <GlobField
          label={t("docbot.link.surface")}
          hint={t("docbot.link.surfaceHint")}
          placeholder={"src/auth/**\nopenapi/**\nREADME.md"}
          value={link.surface}
          problems={fieldProblems("surface")}
          onChange={(surface) => onChange({ surface })}
        />
      </div>
      <div className="grid gap-3 sm:grid-cols-3">
        <Field>
          <FieldLabel>{t("docbot.link.edit")}</FieldLabel>
          <SegmentedControl
            aria-label={t("docbot.link.edit")}
            value={link.edit}
            onValueChange={(v) => {
              const edit = EDITS.find((e) => e === v);
              if (edit) onChange({ edit });
            }}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {EDITS.map((e) => (
              <SegmentedControlItem key={e} value={e} className="flex-1">{t(`docbot.edit.${e}`)}</SegmentedControlItem>
            ))}
          </SegmentedControl>
          <FieldDescription>{t(`docbot.edit.${link.edit}Hint`)}</FieldDescription>
        </Field>
        <ChoiceField
          label={t("docbot.link.ceiling")}
          hint={t("docbot.link.ceilingHint")}
          items={CEILINGS.map((c) => ({ value: c, label: t(`delegate.autonomy.${c}`) }))}
          value={link.ceiling}
          disabled={link.edit === "off"}
          onChange={(v) => {
            const ceiling = CEILINGS.find((c) => c === v);
            if (ceiling) onChange({ ceiling });
          }}
        />
        <ChoiceField
          label={t("docbot.link.publish")}
          hint={t(`docbot.publish.${link.publish}Hint`)}
          items={PUBLISH.map((p) => ({ value: p, label: t(`docbot.publish.${p}`) }))}
          value={link.publish}
          disabled={link.edit === "off"}
          onChange={(v) => {
            const publish = PUBLISH.find((p) => p === v);
            if (publish) onChange({ publish });
          }}
        />
      </div>
      <Field>
        <FieldLabel>{t("docbot.link.instructions")}</FieldLabel>
        <Textarea rows={2} value={link.instructions} onChange={(e) => onChange({ instructions: e.currentTarget.value })} />
        <FieldDescription>{t("docbot.link.instructionsHint")}</FieldDescription>
      </Field>
      {general.map((p) => (
        <p key={p.kind} role="alert" className="text-failed text-sm">{problemText(t, p)}</p>
      ))}
    </FieldSet>
  );
}

function ProjectField({ label, hint, items, value, onChange }: {
  label: string;
  hint: string;
  items: { value: string; label: string }[];
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value || null} items={items} placeholder={t("docbot.link.chooseProject")}
        onValueChange={(v) => typeof v === "string" && onChange(v)}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
      <FieldDescription>{hint}</FieldDescription>
    </Field>
  );
}

function ChoiceField({ label, hint, items, value, disabled, onChange }: {
  label: string;
  hint: string;
  items: { value: string; label: string }[];
  value: string;
  disabled?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Field disabled={disabled}>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} items={items} disabled={disabled} onValueChange={(v) => typeof v === "string" && onChange(v)}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>
          {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
        </SelectContent>
      </Select>
      <FieldDescription>{hint}</FieldDescription>
    </Field>
  );
}

function GlobField({ label, hint, placeholder, value, problems, onChange }: {
  label: string;
  hint: string;
  placeholder: string;
  value: string;
  problems: BotProblem[];
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <Field invalid={problems.length > 0 ? true : undefined}>
      <FieldLabel>{label}</FieldLabel>
      <Textarea rows={3} value={value} onChange={(e) => onChange(e.currentTarget.value)} placeholder={placeholder}
        className="font-mono" spellCheck={false} />
      <FieldDescription>{hint}</FieldDescription>
      {problems.map((p, i) => (
        <p key={`${p.kind}:${"pattern" in p ? p.pattern : ""}:${i}`} role="alert" className="text-failed text-xs break-all">
          {problemText(t, p)}
        </p>
      ))}
    </Field>
  );
}
