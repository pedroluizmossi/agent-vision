import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowRightIcon, PencilIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { sameLines } from "./fields";
import { MODEL_LEVELS } from "@/lib/daemon/model-levels";
import { fieldLabel, itemName, itemNeeds, withoutItem, type ListItem, type StepList } from "@/lib/workflow-list";

/** Texto maior do que isto começa cortado: a divisão toda precisa caber no olho. */
const LONG = 320;

/** A divisão que um passo respondeu, um cartão por parte. Com `onChange`, cada parte pode ser mudada ou tirada. */
export function StepListCards({ list, onChange }: { list: StepList; onChange?: (items: ListItem[]) => void }) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState<number | null>(null);
  const canRemove = !!onChange && list.items.length > Math.max(1, list.min);
  return (
    <div className="flex flex-col gap-3">
      {list.rest.map(([key, value]) => <FieldValue key={key} name={key} value={value} bare={list.rest.length === 1} />)}
      <ol aria-label={t("workflows.parts.label")} className="flex flex-col gap-2">
        {list.items.map((item, i) => {
          const name = itemName(list, item) ?? t("workflows.item", { n: i + 1 });
          return (
            <li key={`${i}:${name}`} aria-label={name} className="border-line bg-surface flex flex-col gap-2 rounded-lg border p-3">
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span aria-hidden className="bg-muted text-muted-fg rounded-pill inline-flex size-5 shrink-0 items-center justify-center text-xs tabular-nums">{i + 1}</span>
                <h5 className="min-w-0 text-sm font-semibold wrap-anywhere">{name}</h5>
                {list.level && typeof item[list.level] === "string" && (
                  <span className="border-line text-muted-fg rounded-pill border px-2 text-xs leading-5">{choiceText(t, item[list.level] as string)}</span>
                )}
                {onChange && (
                  <span className="ms-auto flex gap-1">
                    <Button aria-expanded={editing === i} aria-label={t("workflows.parts.editOf", { name })} className="h-7 text-xs"
                      onClick={() => setEditing(editing === i ? null : i)}>
                      <PencilIcon aria-hidden className="size-3.5" /> <span>{t(editing === i ? "workflows.parts.done" : "workflows.parts.edit")}</span>
                    </Button>
                    <Button aria-label={t("workflows.parts.removeOf", { name })} disabled={!canRemove} className="h-7 text-xs"
                      title={canRemove ? t("workflows.parts.removeOf", { name }) : t("workflows.parts.last")}
                      onClick={() => { setEditing(null); onChange(withoutItem(list, i)); }}>
                      <Trash2Icon aria-hidden className="size-3.5" />
                    </Button>
                  </span>
                )}
              </div>
              {itemNeeds(list, item).length > 0 && (
                <p className="text-muted-fg flex items-center gap-1 text-xs">
                  <ArrowRightIcon aria-hidden className="size-3.5 shrink-0" /> {t("workflows.parts.after", { names: itemNeeds(list, item).join(", ") })}
                </p>
              )}
              {onChange && editing === i
                ? <ItemFields list={list} item={item} onChange={(next) => onChange(list.items.map((old, k) => (k === i ? next : old)))} />
                : Object.entries(item).filter(([key]) => !hidden(list).includes(key)).map(([key, value]) => <FieldValue key={key} name={key} value={value} />)}
            </li>
          );
        })}
      </ol>
    </div>
  );
}

/** Os campos que o cabeçalho do cartão já diz. */
const hidden = (list: StepList) => [list.id, list.needs, list.level];

const isLevel = (value: string) => (MODEL_LEVELS as readonly string[]).includes(value);
const choiceText = (t: (key: string) => string, value: string) => (isLevel(value) ? t(`levels.${value}`) : value);
const isTexts = (value: unknown): value is string[] => Array.isArray(value) && value.every((v) => typeof v === "string");

/** Um campo da resposta: texto, lista de textos ou, no que sobra, o JSON. `bare`: sozinho, dispensa o rótulo. */
function FieldValue({ name, value, bare = false }: { name: string; value: unknown; bare?: boolean }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  if (value == null || value === "" || (Array.isArray(value) && value.length === 0)) return null;
  const long = typeof value === "string" && value.length > LONG;
  return (
    <div className="flex flex-col gap-0.5 text-sm">
      {!bare && <span className="text-muted-fg text-xs font-medium">{fieldLabel(name)}</span>}
      {isTexts(value)
        ? <ul className="list-disc space-y-0.5 ps-5">{value.map((text, i) => <li key={i} className="wrap-anywhere">{text}</li>)}</ul>
        : typeof value === "object"
          ? <pre className="font-mono text-xs whitespace-pre-wrap wrap-anywhere">{JSON.stringify(value, null, 2)}</pre>
          : <p className={cx("whitespace-pre-wrap wrap-anywhere", long && !open && "line-clamp-4")}>{String(value)}</p>}
      {long && (
        <PlainButton aria-expanded={open} className="text-primary w-fit text-xs underline-offset-2 hover:underline" onClick={() => setOpen(!open)}>
          {t(open ? "workflows.parts.less" : "workflows.parts.more")}
        </PlainButton>
      )}
    </div>
  );
}

/** A parte em edição. O nome fica: é por ele que as outras partes a esperam. */
function ItemFields({ list, item, onChange }: { list: StepList; item: ListItem; onChange: (item: ListItem) => void }) {
  const { t } = useTranslation();
  const set = (key: string, value: unknown) => onChange({ ...item, [key]: value });
  return (
    <div className="flex flex-col gap-3">
      {Object.entries(item).filter(([key]) => key !== list.id && key !== list.needs).map(([key, value]) => {
        const choices = list.choices[key] ?? (key === list.level ? [...MODEL_LEVELS] : undefined);
        if (choices) return <ChoiceField key={key} label={key === list.level ? t("workflows.parts.level") : fieldLabel(key)} value={String(value)} choices={choices} onChange={(next) => set(key, next)} />;
        if (typeof value === "string") {
          return <TextField key={key} name={key} value={value} rows={Math.min(10, Math.max(3, Math.ceil(value.length / 90)))} onChange={(next) => set(key, next)} />;
        }
        return isTexts(value) ? <LinesField key={key} name={key} value={value} onChange={(next) => set(key, next)} /> : <FieldValue key={key} name={key} value={value} />;
      })}
    </div>
  );
}

function ChoiceField({ label, value, choices, onChange }: { label: string; value: string; choices: string[]; onChange: (value: string) => void }) {
  const { t } = useTranslation();
  const items = choices.map((choice) => ({ value: choice, label: choiceText(t, choice) }));
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <Select value={value} items={items} onValueChange={(v) => typeof v === "string" && onChange(v)}>
        <SelectTrigger className="w-full justify-between sm:w-56"><SelectValue /></SelectTrigger>
        <SelectContent>{items.map((choice) => <SelectItem key={choice.value} value={choice.value}>{choice.label}</SelectItem>)}</SelectContent>
      </Select>
    </Field>
  );
}

function TextField({ name, value, rows, onChange }: { name: string; value: string; rows: number; onChange: (value: string) => void }) {
  return (
    <Field>
      <FieldLabel>{fieldLabel(name)}</FieldLabel>
      <Textarea rows={rows} value={value} onChange={(e) => onChange(e.currentTarget.value)} />
    </Field>
  );
}

/** Uma lista de textos, um por linha. A linha vazia fica enquanto se escreve e não vai na lista. */
function LinesField({ name, value, onChange }: { name: string; value: string[]; onChange: (value: string[]) => void }) {
  const { t } = useTranslation();
  const [draft, setText] = useState(() => value.join("\n"));
  // "Desfazer" muda a lista por fora: o que foi digitado só vale enquanto diz o mesmo que ela.
  const text = sameLines(draft, value.join("\n")) ? draft : value.join("\n");
  return (
    <Field>
      <FieldLabel>{t("workflows.parts.lines", { name: fieldLabel(name) })}</FieldLabel>
      <Textarea rows={Math.max(2, value.length + 1)} value={text} onChange={(e) => {
        setText(e.currentTarget.value);
        onChange(e.currentTarget.value.split("\n").map((line) => line.trim()).filter(Boolean));
      }} />
    </Field>
  );
}
