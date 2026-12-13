import { useEffect, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Autonomy, BotLink, BotLinkInput, LinkEdit, PublishWhen } from "@/api";
import { PRIMARY } from "@/components/bots/BotsArea";
import { linkSentences } from "@/lib/bots";
import { useProjects, useSaveLink } from "@/lib/daemon";
import { MAX_GLOBS, emptyLink, formatGlobs, linkInputOf, linkProblems, parseGlobs, type LinkField, type LinkProblem } from "@/lib/docbot";
import { defineControl } from "@/lib/control-actions";

const saveAction = defineControl("linkDialog.save", "links.dialog.save");


const EDITS: readonly LinkEdit[] = ["off", "propose", "allowed"];
const CEILINGS: readonly Autonomy[] = ["read_only", "edit"];
const PUBLISH: readonly PublishWhen[] = ["immediately", "on_source_merge", "on_source_release"];

/** O vínculo como o formulário guarda: as listas de padrões ficam no texto digitado, uma por linha. */
type Draft = Omit<BotLinkInput, "read" | "surface"> & { read: string; surface: string };

const draftOf = (link: BotLink | null): Draft => {
  const input = link ? linkInputOf(link) : emptyLink();
  return { ...input, read: formatGlobs(input.read), surface: formatGlobs(input.surface) };
};

const inputOf = (draft: Draft): BotLinkInput => ({
  ...draft,
  name: (draft.name ?? "").trim(),
  role: draft.role.trim(),
  instructions: draft.instructions.trim(),
  read: parseGlobs(draft.read),
  surface: parseGlobs(draft.surface),
});

export function linkProblemText(t: TFunction, problem: LinkProblem): string {
  switch (problem.kind) {
    case "glob":
      return t(`docbot.glob.${problem.error}`, { pattern: problem.pattern });
    case "tooManyGlobs":
      return t("docbot.problem.tooManyGlobs", { max: MAX_GLOBS });
    default:
      return t(`docbot.problem.${problem.kind}`);
  }
}

/**
 * Cria ou muda um vínculo entre projetos. Cada campo diz para que serve, e o quadro "Em resumo" repete em frases o
 * que um bot poderá fazer com ele. Mudar um vínculo vale para todos os bots que o usam.
 */
export function LinkDialog({ open, editing, usedBy = [], onClose, onSaved }: {
  open: boolean;
  editing: BotLink | null;
  /** Nomes dos bots que usam o vínculo, para avisar que a mudança vale para todos. */
  usedBy?: readonly string[];
  onClose: () => void;
  onSaved?: (link: BotLink) => void;
}) {
  const { t } = useTranslation();
  const save = useSaveLink();
  const projects = useProjects();
  const [draft, setDraft] = useState<Draft>(() => draftOf(editing));
  const [error, setError] = useState<string | null>(null);
  const [tried, setTried] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDraft(draftOf(editing));
    setError(null);
    setTried(false);
    // Só a abertura (ou outro vínculo) reinicia o formulário.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, editing?.id]);

  const input = inputOf(draft);
  const problems = linkProblems(input);
  const projectItems = (projects.data ?? []).map((p) => ({ value: p.id, label: p.name }));
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));
  const fieldProblems = (field: LinkField) =>
    problems.filter((p): p is Extract<LinkProblem, { field: LinkField }> => "field" in p && p.field === field);
  const general = problems.filter((p) => p.kind === "linkProjects" || p.kind === "linkCeiling");

  const submit = async () => {
    setTried(true);
    setError(null);
    if (problems.length > 0) return;
    try {
      const saved = await save.mutateAsync({ id: editing?.id ?? null, input });
      onSaved?.(saved);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("links.saveError"));
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-lg gap-4">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{editing ? t("links.dialog.editTitle") : t("links.dialog.newTitle")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">{t("links.dialog.description")}</DialogDescription>
        </div>
        {usedBy.length > 0 && (
          <p className="text-cancelled text-sm">{t("links.dialog.sharedWarning", { bots: usedBy.join(", "), count: usedBy.length })}</p>
        )}

        <div className="grid gap-3 sm:grid-cols-2">
          <ProjectField label={t("docbot.link.from")} hint={t("links.field.fromHint")} items={projectItems} value={draft.from_project}
            onChange={(from_project) => set({ from_project })} />
          <ProjectField label={t("docbot.link.to")} hint={t("links.field.toHint")} items={projectItems} value={draft.to_project}
            onChange={(to_project) => set({ to_project })} />
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field>
            <FieldLabel>{t("links.field.name")}</FieldLabel>
            <Input value={draft.name ?? ""} onChange={(e) => set({ name: e.currentTarget.value })} placeholder={t("links.field.namePlaceholder")} autoComplete="off" />
            <FieldDescription>{t("links.field.nameHint")}</FieldDescription>
          </Field>
          <Field>
            <FieldLabel>{t("docbot.link.role")}</FieldLabel>
            <Input value={draft.role} onChange={(e) => set({ role: e.currentTarget.value })} placeholder={t("docbot.link.rolePlaceholder")} autoComplete="off" />
            <FieldDescription>{t("links.field.roleHint")}</FieldDescription>
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <GlobField label={t("links.field.surface")} hint={t("links.field.surfaceHint")} placeholder={"src/auth/**\nopenapi/**\nREADME.md"}
            value={draft.surface} problems={fieldProblems("surface")} onChange={(surface) => set({ surface })} />
          <GlobField label={t("links.field.read")} hint={t("links.field.readHint")} placeholder={"content/**/*.md\ncontent/**/*.mdx"}
            value={draft.read} problems={fieldProblems("read")} onChange={(read) => set({ read })} />
        </div>
        <Field>
          <FieldLabel>{t("links.field.edit")}</FieldLabel>
          <SegmentedControl
            aria-label={t("links.field.edit")}
            value={draft.edit}
            onValueChange={(v) => {
              const edit = EDITS.find((e) => e === v);
              if (edit) set({ edit });
            }}
            className="w-full"
          >
            <SegmentedControlIndicator />
            {EDITS.map((e) => <SegmentedControlItem key={e} value={e} className="flex-1">{t(`docbot.edit.${e}`)}</SegmentedControlItem>)}
          </SegmentedControl>
          <FieldDescription>{t(`docbot.edit.${draft.edit}Hint`)}</FieldDescription>
        </Field>
        {draft.edit !== "off" && (
          <div className="grid gap-3 sm:grid-cols-2">
            <ChoiceField
              label={t("docbot.link.ceiling")}
              hint={t("links.field.ceilingHint")}
              items={CEILINGS.map((c) => ({ value: c, label: t(`delegate.autonomy.${c}`) }))}
              value={draft.ceiling}
              onChange={(v) => {
                const ceiling = CEILINGS.find((c) => c === v);
                if (ceiling) set({ ceiling });
              }}
            />
            <ChoiceField
              label={t("docbot.link.publish")}
              hint={t(`docbot.publish.${draft.publish}Hint`)}
              items={PUBLISH.map((p) => ({ value: p, label: t(`docbot.publish.${p}`) }))}
              value={draft.publish}
              onChange={(v) => {
                const publish = PUBLISH.find((p) => p === v);
                if (publish) set({ publish });
              }}
            />
          </div>
        )}
        <Field>
          <FieldLabel>{t("docbot.link.instructions")}</FieldLabel>
          <Textarea rows={2} value={draft.instructions} onChange={(e) => set({ instructions: e.currentTarget.value })} />
          <FieldDescription>{t("links.field.instructionsHint")}</FieldDescription>
        </Field>

        {input.from_project && input.to_project && (
          <section aria-labelledby="link-summary" className="bg-muted flex flex-col gap-1 rounded-lg p-3">
            <h3 id="link-summary" className="text-sm font-semibold">{t("links.dialog.summary")}</h3>
            <ul className="list-disc ps-5 text-sm">
              {linkSentences(t, input, projects.data).map((sentence) => <li key={sentence}>{sentence}</li>)}
            </ul>
          </section>
        )}

        {tried && general.map((p) => <p key={p.kind} role="alert" className="text-failed text-sm">{linkProblemText(t, p)}</p>)}
        {error && <p role="alert" className="text-failed text-sm break-words">{error}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose>{t("docbot.cancel")}</DialogClose>
          <Button {...saveAction.button(() => void submit(), { disabled: save.isPending })} className={PRIMARY}>{t("links.dialog.save")}</Button>
        </div>
      </DialogContent>
    </Dialog>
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

function ChoiceField({ label, hint, items, value, onChange }: {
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

function GlobField({ label, hint, placeholder, value, problems, onChange }: {
  label: string;
  hint: string;
  placeholder: string;
  value: string;
  problems: LinkProblem[];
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
          {linkProblemText(t, p)}
        </p>
      ))}
    </Field>
  );
}
