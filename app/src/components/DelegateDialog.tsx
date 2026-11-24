import { useState, type FormEvent } from "react";
import { SendIcon, TriangleAlertIcon } from "lucide-react";
import { api, type AgentInfo, type AgentKind, type Autonomy, type Task } from "@/api";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Kbd, KbdGroup } from "@/components/ui/kbd";
import { Textarea } from "@/components/ui/textarea";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { usePersistentState } from "@/hooks/use-orchestrator";
import { cn } from "@/lib/utils";

const ROLE_SUGGESTIONS = [
  "implementador",
  "revisor",
  "testador",
  "documentador",
  "pesquisador",
  "arquiteto",
];

const AUTONOMY: { id: Autonomy; label: string; hint: string }[] = [
  { id: "read_only", label: "Somente leitura", hint: "Analisa e planeja, sem alterar arquivos." },
  { id: "edit", label: "Pode editar", hint: "Edita arquivos dentro do diretório de trabalho." },
  { id: "full", label: "Total", hint: "Sem sandbox nem aprovações. Use com cuidado." },
];

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  agents: AgentInfo[];
  onCreated: (t: Task) => void;
}

export function DelegateDialog({ open, onOpenChange, agents, onCreated }: Props) {
  const [agent, setAgent] = usePersistentState<AgentKind>("av.agent", "claude_code");
  const [cwd, setCwd] = usePersistentState("av.cwd", "~");
  const [autonomy, setAutonomy] = usePersistentState<Autonomy>("av.autonomy", "edit");
  const [role, setRole] = useState("");
  const [model, setModel] = useState("");
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);

  const selectedAgent = agents.find((a) => a.kind === agent);
  const canSubmit = prompt.trim() !== "" && !sending && selectedAgent?.available !== false;

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!canSubmit) return;
    setSending(true);
    setError(null);
    try {
      const task = await api.submit({
        agent,
        prompt,
        cwd,
        role: role.trim() || null,
        model: model.trim() || null,
        autonomy,
      });
      setPrompt("");
      setRole("");
      setModel("");
      onCreated(task);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setSending(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-xl">
        <form onSubmit={submit} className="flex flex-col gap-6">
          <DialogHeader>
            <DialogTitle>Delegar tarefa</DialogTitle>
            <DialogDescription>
              Escolha o agent, a função e o que ele deve fazer. Você acompanha tudo ao vivo.
            </DialogDescription>
          </DialogHeader>

          <FieldGroup>
            <Field>
              <FieldLabel>Agent</FieldLabel>
              <ToggleGroup
                type="single"
                variant="outline"
                spacing={2}
                value={agent}
                onValueChange={(v) => v && setAgent(v as AgentKind)}
                className="w-full"
              >
                {agents.map((a) => (
                  <ToggleGroupItem
                    key={a.kind}
                    value={a.kind}
                    disabled={!a.available}
                    className="h-auto flex-1 flex-col items-start gap-0.5 px-3 py-2"
                  >
                    <span className="font-medium">{a.label}</span>
                    <span className="text-muted-foreground font-mono text-xs">
                      {a.available ? a.binary : "não instalado"}
                    </span>
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
            </Field>

            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="role">Função</FieldLabel>
                <Input
                  id="role"
                  list="role-suggestions"
                  value={role}
                  onChange={(e) => setRole(e.target.value)}
                  placeholder="ex.: revisor"
                />
                <datalist id="role-suggestions">
                  {ROLE_SUGGESTIONS.map((r) => (
                    <option key={r} value={r} />
                  ))}
                </datalist>
              </Field>
              <Field>
                <FieldLabel htmlFor="model">Modelo</FieldLabel>
                <Input
                  id="model"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  placeholder={agent === "claude_code" ? "padrão (ex.: sonnet)" : "padrão (ex.: gpt-5)"}
                />
              </Field>
            </div>

            <Field>
              <FieldLabel htmlFor="cwd">Diretório de trabalho</FieldLabel>
              <Input
                id="cwd"
                value={cwd}
                onChange={(e) => setCwd(e.target.value)}
                spellCheck={false}
                className="font-mono text-xs"
              />
            </Field>

            <Field>
              <FieldLabel>Autonomia</FieldLabel>
              <ToggleGroup
                type="single"
                variant="outline"
                value={autonomy}
                onValueChange={(v) => v && setAutonomy(v as Autonomy)}
                className="w-full"
              >
                {AUTONOMY.map((a) => (
                  <ToggleGroupItem key={a.id} value={a.id} className="flex-1">
                    {a.label}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
              <FieldDescription
                className={cn(autonomy === "full" && "text-cancelled flex items-center gap-1.5")}
              >
                {autonomy === "full" && <TriangleAlertIcon className="size-3.5" />}
                {AUTONOMY.find((a) => a.id === autonomy)?.hint}
              </FieldDescription>
            </Field>

            <Field data-invalid={!!error || undefined}>
              <FieldLabel htmlFor="prompt">Instruções</FieldLabel>
              <Textarea
                id="prompt"
                autoFocus
                rows={6}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void submit();
                }}
                placeholder="O que esse agent deve fazer?"
                className="min-h-32"
              />
              {error && <FieldError>{error}</FieldError>}
            </Field>
          </FieldGroup>

          <DialogFooter className="items-center sm:justify-between">
            <span className="text-muted-foreground hidden items-center gap-1.5 text-xs sm:flex">
              <KbdGroup>
                <Kbd>Ctrl</Kbd>
                <Kbd>Enter</Kbd>
              </KbdGroup>
              para enviar
            </span>
            <div className="flex gap-2">
              <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
                Cancelar
              </Button>
              <Button type="submit" disabled={!canSubmit}>
                <SendIcon /> {sending ? "Delegando…" : "Delegar"}
              </Button>
            </div>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
