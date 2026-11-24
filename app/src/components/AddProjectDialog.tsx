import { useState } from "react";
import { FolderOpenIcon, FolderPlusIcon } from "lucide-react";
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
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { useAddProject } from "@/lib/daemon";
import { canPickDirectory, pickDirectory } from "@/lib/projects";

export function AddProjectDialog({ disabled }: { disabled?: boolean }) {
  const addProject = useAddProject();
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState("");
  const [error, setError] = useState<string | null>(null);

  const add = async (dir: string) => {
    if (!dir.trim()) return;
    setError(null);
    try {
      const project = await addProject.mutateAsync(dir.trim());
      setOpen(false);
      toast.success("Projeto adicionado", { description: project.path });
    } catch (e) {
      setError((e as Error).message);
    }
  };

  const browse = async () => {
    try {
      const picked = await pickDirectory("Escolher pasta do projeto");
      if (picked) {
        setPath(picked);
        await add(picked);
      }
    } catch (e) {
      setError((e as Error).message);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setPath("");
        setError(null);
      }
      setOpen(next);
    }}>
      <DialogTrigger aria-label="Adicionar projeto" title="Adicionar projeto" disabled={disabled} className="h-7 gap-1 px-2 text-xs">
        <FolderPlusIcon aria-hidden className="size-3.5" /> Adicionar
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="w-[min(32rem,calc(100vw-2rem))]">
        <form className="flex flex-col gap-5" onSubmit={(e) => {
          e.preventDefault();
          void add(path);
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">Adicionar projeto</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              O app só lê tarefas e sessões locais de diretórios que você adicionar.
            </DialogDescription>
          </div>
          <Field invalid={error != null}>
            <FieldLabel>Diretório do projeto</FieldLabel>
            <div className="flex gap-2">
              <Input
                autoFocus
                value={path}
                onValueChange={setPath}
                placeholder="~/Projetos/meu-app"
                spellCheck={false}
                className="min-w-0 flex-1 font-mono text-xs"
              />
              {canPickDirectory() && (
                <Button onClick={() => void browse()} disabled={addProject.isPending}>
                  <FolderOpenIcon aria-hidden /> Escolher pasta…
                </Button>
              )}
            </div>
            {error ? <FieldError match>{error}</FieldError> : <FieldDescription>Use ~ para seu diretório pessoal.</FieldDescription>}
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>Cancelar</DialogClose>
            <Button type="submit" disabled={!path.trim() || addProject.isPending} className="bg-primary text-primary-fg border-primary">
              {addProject.isPending ? "Adicionando…" : "Salvar projeto"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
