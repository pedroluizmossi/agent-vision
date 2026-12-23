import { useId, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BracesIcon } from "lucide-react";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";

/** O bloco do YAML perde a quebra do fim: o que a pessoa digita ali fica no campo até ela continuar. */
const trimmed = (text: string) => text.replace(/\n+$/, "");

/** Compara listas editadas uma por linha: ignora espaços extras e linhas vazias enquanto o texto é digitado. */
export const sameLines = (a: string, b: string) =>
  a.split("\n").map((line) => line.trim()).filter(Boolean).join("\n") === b.split("\n").map((line) => line.trim()).filter(Boolean).join("\n");

/** O texto em edição: segue o YAML quando ele muda por fora e, enquanto for o mesmo texto, guarda o que foi digitado. */
function useDraft(value: string, same: (draft: string, value: string) => boolean = (a, b) => trimmed(a) === trimmed(b)) {
  const [state, setState] = useState({ value, draft: trimmed(value) });
  if (state.value !== value) setState({ value, draft: same(state.draft, value) ? state.draft : trimmed(value) });
  return [same(state.draft, value) ? state.draft : trimmed(value), (draft: string) => setState((old) => ({ ...old, draft }))] as const;
}

export function TextRow({ label, value, hint, placeholder, onChange }: {
  label: string;
  value: string;
  hint?: ReactNode;
  placeholder?: string;
  onChange: (value: string) => void;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Input value={value} placeholder={placeholder} autoComplete="off" spellCheck={false} onChange={(e) => onChange(e.currentTarget.value)} />
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}

/** Um texto que só vale quando a pessoa termina de escrever (o id, que outros passos citam). */
export function CommitRow({ label, value, hint, onCommit }: { label: string; value: string; hint?: ReactNode; onCommit: (value: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft.trim() !== value) onCommit(draft.trim());
    setDraft(null);
  };
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Input value={draft ?? value} autoComplete="off" spellCheck={false} className="font-mono" onChange={(e) => setDraft(e.currentTarget.value)} onBlur={commit}
        onKeyDown={(e) => {
          if (e.key !== "Enter") return;
          e.preventDefault();
          commit();
        }} />
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}

/** Um texto longo; com `references`, um menu põe no cursor o que o passo pode citar. */
export function AreaRow({ label, value, rows = 6, hint, references, same, onChange }: {
  label: string;
  value: string;
  rows?: number;
  hint?: ReactNode;
  references?: readonly string[];
  same?: (draft: string, value: string) => boolean;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const area = useRef<HTMLTextAreaElement>(null);
  const [draft, setDraft] = useDraft(value, same);
  const change = (next: string) => {
    setDraft(next);
    onChange(next);
  };
  const insert = (reference: string) => {
    const at = area.current?.selectionStart ?? draft.length;
    const end = area.current?.selectionEnd ?? at;
    change(`${draft.slice(0, at)}{{ ${reference} }}${draft.slice(end)}`);
  };
  return (
    <Field>
      <div className="flex items-center justify-between gap-2">
        <FieldLabel>{label}</FieldLabel>
        {references && references.length > 0 && (
          <Menu>
            <MenuTrigger aria-label={t("workflows.editor.insertIn", { field: label })} title={t("workflows.editor.insertHint")}
              className="text-muted-fg hover:text-fg h-auto gap-1 border-transparent bg-transparent p-0 text-xs shadow-none">
              <BracesIcon aria-hidden className="size-3.5" /> <span>{t("workflows.editor.insert")}</span>
            </MenuTrigger>
            <MenuContent className="max-h-72 min-w-56 overflow-y-auto">
              {references.map((reference) => <MenuItem key={reference} className="font-mono text-xs" onSelect={() => insert(reference)}>{reference}</MenuItem>)}
            </MenuContent>
          </Menu>
        )}
      </div>
      <Textarea ref={area} rows={rows} value={draft} className="text-sm" onChange={(e) => change(e.currentTarget.value)} />
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}

export interface Choice {
  value: string;
  label: string;
}

/** Uma escolha numa lista. Um valor escrito à mão que a lista não tem aparece como está: a conferência diz se ele vale. */
export function ChoiceRow({ label, value, choices, placeholder, hint, onChange }: {
  label: string;
  value: string;
  choices: readonly Choice[];
  placeholder?: string;
  hint?: ReactNode;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const items = value && !choices.some((c) => c.value === value) ? [...choices, { value, label: value }] : [...choices];
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value || null} items={items} placeholder={placeholder} onValueChange={(next) => typeof next === "string" && onChange(next)}>
        <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
        <SelectContent>{items.map((item) => <SelectItem key={`${id}:${item.value}`} value={item.value}>{item.label}</SelectItem>)}</SelectContent>
      </Select>
      {hint && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}
