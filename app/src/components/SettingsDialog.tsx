import { useState } from "react";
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
import { Input } from "@ui-sdk/react/input";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { AGENT_LABEL, isAgentKind } from "@/api";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

export function SettingsDialog({
  settings,
  onSave,
}: {
  settings: UserSettings;
  onSave: (next: UserSettings) => void;
}) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(settings);
  const [saveFailed, setSaveFailed] = useState(false);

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
          const cwd = draft.cwd.trim();
          if (!cwd) return;
          try {
            onSave({ ...draft, cwd });
            setOpen(false);
          } catch {
            setSaveFailed(true);
          }
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle>Configurações</DialogTitle>
            <DialogDescription>Preferências salvas localmente neste app.</DialogDescription>
          </div>

          <Field>
            <FieldLabel>Tema</FieldLabel>
            <SegmentedControl value={draft.theme} onValueChange={(theme) => {
              if (theme === "system" || theme === "light" || theme === "dark") {
                setDraft((current) => ({ ...current, theme }));
              }
            }} className="w-full [&>button]:flex-1">
              <SegmentedControlIndicator />
              <SegmentedControlItem value="system">Sistema</SegmentedControlItem>
              <SegmentedControlItem value="light">Claro</SegmentedControlItem>
              <SegmentedControlItem value="dark">Escuro</SegmentedControlItem>
            </SegmentedControl>
          </Field>

          <div className="border-line flex flex-col gap-4 border-t pt-4">
            <div>
              <h3 className="font-semibold">Novas tarefas</h3>
              <p className="text-muted-fg text-sm">Você pode alterar esses padrões ao delegar cada tarefa.</p>
            </div>
            <Field>
              <FieldLabel>Agent padrão</FieldLabel>
              <SegmentedControl value={draft.agent} onValueChange={(agent) => {
                if (isAgentKind(agent)) {
                  setDraft((current) => ({ ...current, agent }));
                }
              }} className="w-full [&>button]:flex-1">
                <SegmentedControlIndicator />
                {Object.entries(AGENT_LABEL).map(([value, label]) => (
                  <SegmentedControlItem key={value} value={value}>{label}</SegmentedControlItem>
                ))}
              </SegmentedControl>
            </Field>
            <Field>
              <FieldLabel>Diretório padrão</FieldLabel>
              <Input value={draft.cwd} onValueChange={(cwd) => setDraft((current) => ({ ...current, cwd }))}
                required spellCheck={false} className="w-full font-mono" />
              <FieldDescription>Use ~ para seu diretório pessoal.</FieldDescription>
            </Field>
            <Field>
              <FieldLabel>Autonomia padrão</FieldLabel>
              <SegmentedControl value={draft.autonomy} onValueChange={(autonomy) => {
                if (autonomy === "read_only" || autonomy === "edit") {
                  setDraft((current) => ({ ...current, autonomy }));
                }
              }} className="w-full [&>button]:flex-1">
                <SegmentedControlIndicator />
                <SegmentedControlItem value="read_only">Somente leitura</SegmentedControlItem>
                <SegmentedControlItem value="edit">Pode editar</SegmentedControlItem>
              </SegmentedControl>
              <FieldDescription>Autonomia total só pode ser escolhida por tarefa.</FieldDescription>
            </Field>
          </div>

          {saveFailed && <p role="alert" className="text-failed text-sm">Não foi possível salvar as configurações neste app.</p>}
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={() => setDraft(DEFAULT_SETTINGS)}>Restaurar padrões</Button>
            <DialogClose>Cancelar</DialogClose>
            <Button type="submit" disabled={!draft.cwd.trim()} className="bg-primary text-primary-fg border-primary">
              Salvar configurações
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
