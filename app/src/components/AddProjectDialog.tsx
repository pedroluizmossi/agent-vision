import { useState } from "react";
import { useCommand } from "@/lib/commands";
import { useTranslation } from "react-i18next";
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
  const { t } = useTranslation();
  const addProject = useAddProject();
  const [open, setOpen] = useState(false);
  useCommand("add-project", () => {
    if (!disabled) setOpen(true);
  });
  const [path, setPath] = useState("");
  const [error, setError] = useState<{ key: "projects.addError" | "projects.browseError"; detail: string } | null>(null);

  const add = async (dir: string) => {
    if (!dir.trim()) return;
    setError(null);
    try {
      const project = await addProject.mutateAsync(dir.trim());
      setOpen(false);
      toast.success(t("projects.added"), { description: project.path });
    } catch (e) {
      setError({ key: "projects.addError", detail: e instanceof Error ? e.message : "" });
    }
  };

  const browse = async () => {
    try {
      const picked = await pickDirectory(t("projects.pickDirectory"));
      if (picked) {
        setPath(picked);
        await add(picked);
      }
    } catch (e) {
      setError({ key: "projects.browseError", detail: e instanceof Error ? e.message : typeof e === "string" ? e : "" });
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
      {/* Texto solto não conta para o :only-child do web.css, que deixaria o botão quadrado (só ícone). */}
      <DialogTrigger aria-label={t("projects.addProject")} title={t("projects.addProject")} disabled={disabled} className="h-7 gap-1 px-2 text-xs">
        <FolderPlusIcon aria-hidden className="size-3.5" /> <span>{t("projects.add")}</span>
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="w-[min(32rem,calc(100vw-2rem))]">
        <form className="flex flex-col gap-5" onSubmit={(e) => {
          e.preventDefault();
          void add(path);
        }}>
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{t("projects.addProject")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t("projects.addDescription")}
            </DialogDescription>
          </div>
          <Field invalid={error != null}>
            <FieldLabel>{t("projects.directory")}</FieldLabel>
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
                  <FolderOpenIcon aria-hidden /> {t("projects.browse")}
                </Button>
              )}
            </div>
            {error ? (
              <FieldError match>
                {error.detail ? t("projects.errorWithDetail", { message: t(error.key), detail: error.detail }) : t(error.key)}
              </FieldError>
            ) : <FieldDescription>{t("projects.homeHint")}</FieldDescription>}
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={!path.trim() || addProject.isPending} className="bg-primary text-primary-fg border-primary">
              {t(addProject.isPending ? "projects.adding" : "projects.save")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
