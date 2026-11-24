import { useEffect, useState, type ReactNode } from "react";
import { SettingsIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { AGENT_LABEL, isAgentKind } from "@/api";
import {
  ACCENTS,
  CODE_FONT_SIZES,
  DEFAULT_SETTINGS,
  DENSITIES,
  FONT_SIZES,
  isOneOf,
  MOTIONS,
  PRESETS,
  RADII,
  THEMES,
  type Accent,
  type UserSettings,
} from "@/lib/user-settings";

const ACCENT_LABEL: Record<Accent, string> = {
  preset: "Do tema",
  neutral: "Neutro",
  indigo: "Indigo",
  blue: "Azul",
  cyan: "Ciano",
  green: "Verde",
  amber: "Âmbar",
  pink: "Rosa",
  violet: "Violeta",
};

export function SettingsDialog({
  settings,
  onSave,
  onPreview,
}: {
  settings: UserSettings;
  onSave: (next: UserSettings) => void;
  onPreview: (draft: UserSettings | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(settings);
  const [saveFailed, setSaveFailed] = useState(false);

  useEffect(() => onPreview(open ? draft : null), [open, draft, onPreview]);

  const set = <K extends keyof UserSettings>(key: K, value: UserSettings[K]) =>
    setDraft((current) => ({ ...current, [key]: value }));

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setDraft(settings);
        setSaveFailed(false);
      }
      setOpen(next);
    }}>
      <DialogTrigger aria-label="Configurações" title="Configurações">
        <SettingsIcon aria-hidden="true" />
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="max-h-[calc(100dvh-2rem)] w-[min(36rem,calc(100vw-2rem))] overflow-y-auto">
        <form className="flex flex-col gap-5" onSubmit={(event) => {
          event.preventDefault();
          try {
            onSave(draft);
            setOpen(false);
          } catch {
            setSaveFailed(true);
          }
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle>Configurações</DialogTitle>
            <DialogDescription>Preferências salvas localmente neste app.</DialogDescription>
          </div>

          <Section title="Aparência" description="A prévia aparece na hora; só fica gravada ao salvar.">
            <Choice
              label="Modo"
              value={draft.theme}
              options={[["system", "Sistema"], ["light", "Claro"], ["dark", "Escuro"]]}
              onChange={(v) => isOneOf(THEMES, v) && set("theme", v)}
            />
            <Choice
              label="Tema"
              value={draft.preset}
              options={[["graphite", "Grafite"], ["indigo", "Indigo"], ["contrast", "Alto contraste"]]}
              onChange={(v) => isOneOf(PRESETS, v) && set("preset", v)}
            />
            <Field>
              <FieldLabel>Cor de destaque</FieldLabel>
              <RadioGroup
                value={draft.accent}
                onValueChange={(v) => isOneOf(ACCENTS, v) && set("accent", v)}
                className="grid grid-cols-3 gap-2"
              >
                {ACCENTS.map((accent) => (
                  <label key={accent} className="border-line flex items-center gap-2 border px-2 py-1.5 has-[[data-checked]]:border-primary">
                    <Radio value={accent}>
                      <RadioIndicator />
                    </Radio>
                    <span aria-hidden="true" data-av-swatch={accent} className="size-3 shrink-0 rounded-full" />
                    {ACCENT_LABEL[accent]}
                  </label>
                ))}
              </RadioGroup>
            </Field>
            <Choice
              label="Tamanho da fonte"
              value={draft.fontSize}
              options={[["sm", "Pequena"], ["md", "Média"], ["lg", "Grande"]]}
              onChange={(v) => isOneOf(FONT_SIZES, v) && set("fontSize", v)}
            />
            <Choice
              label="Densidade"
              value={draft.density}
              options={[["comfortable", "Confortável"], ["compact", "Compacta"]]}
              onChange={(v) => isOneOf(DENSITIES, v) && set("density", v)}
            />
            <Choice
              label="Arredondamento"
              value={draft.radius}
              options={[["none", "Nenhum"], ["sm", "Pequeno"], ["md", "Médio"]]}
              onChange={(v) => isOneOf(RADII, v) && set("radius", v)}
            />
            <Choice
              label="Fonte do código e do terminal"
              description="Tamanho em pixels."
              value={draft.codeFontSize}
              options={CODE_FONT_SIZES.map((size) => [size, size])}
              onChange={(v) => isOneOf(CODE_FONT_SIZES, v) && set("codeFontSize", v)}
            />
            <Choice
              label="Reduzir animações"
              value={draft.reduceMotion}
              options={[["system", "Seguir sistema"], ["always", "Sempre"], ["never", "Nunca"]]}
              onChange={(v) => isOneOf(MOTIONS, v) && set("reduceMotion", v)}
            />
          </Section>

          <Section title="Novas tarefas" description="Você pode alterar esses padrões ao delegar cada tarefa.">
            <Choice
              label="Agent padrão"
              value={draft.agent}
              options={Object.entries(AGENT_LABEL)}
              onChange={(v) => isAgentKind(v) && set("agent", v)}
            />
            <Choice
              label="Autonomia padrão"
              description="Autonomia total só pode ser escolhida por tarefa."
              value={draft.autonomy}
              options={[["read_only", "Somente leitura"], ["edit", "Pode editar"]]}
              onChange={(v) => (v === "read_only" || v === "edit") && set("autonomy", v)}
            />
          </Section>

          {saveFailed && <p role="alert" className="text-failed text-sm">Não foi possível salvar as configurações neste app.</p>}
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={() => setDraft(DEFAULT_SETTINGS)}>Restaurar padrões</Button>
            <DialogClose>Cancelar</DialogClose>
            <Button type="submit" className="bg-primary text-primary-fg border-primary">
              Salvar configurações
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Section({ title, description, children }: { title: string; description: string; children: ReactNode }) {
  return (
    <div className="border-line flex flex-col gap-4 border-t pt-4">
      <div>
        <h3 className="font-semibold">{title}</h3>
        <p className="text-muted-fg text-sm">{description}</p>
      </div>
      {children}
    </div>
  );
}

function Choice({
  label,
  description,
  value,
  options,
  onChange,
}: {
  label: string;
  description?: string;
  value: string;
  options: readonly (readonly [string, string])[];
  onChange: (value: string | null) => void;
}) {
  return (
    <Field>
      <FieldLabel>{label}</FieldLabel>
      <SegmentedControl value={value} onValueChange={onChange} className="w-full [&>button]:flex-1">
        <SegmentedControlIndicator />
        {options.map(([optionValue, optionLabel]) => (
          <SegmentedControlItem key={optionValue} value={optionValue}>{optionLabel}</SegmentedControlItem>
        ))}
      </SegmentedControl>
      {description && <FieldDescription>{description}</FieldDescription>}
    </Field>
  );
}
