import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { FolderOpenIcon, FolderPlusIcon, FolderSearchIcon } from "lucide-react";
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
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import type { Project, ProjectDiscoveryResult } from "@/api";
import { useAddProject, useDiscoverProjects } from "@/lib/daemon";
import { ProjectDiscovery } from "@/components/ProjectDiscovery";
import { canPickDirectory, pickDirectory } from "@/lib/projects";
import { CloneProjectForm } from "@/components/CloneProjectForm";
import { FolderBrowser } from "@/components/FolderBrowser";

export function AddProjectDialog({ disabled }: { disabled?: boolean }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  // Cada abertura começa um formulário limpo.
  const [session, setSession] = useState(0);

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setBrowsing(false);
        setSession((n) => n + 1);
      }
      setOpen(next);
    }}>
      {/* Texto solto não conta para o :only-child do web.css, que deixaria o botão quadrado (só ícone). */}
      <DialogTrigger aria-label={t("projects.addProject")} title={t("projects.addProject")} disabled={disabled} className="h-7 gap-1 px-2 text-xs">
        <FolderPlusIcon aria-hidden className="size-3.5" /> <span className="av-add-project-label">{t("projects.add")}</span>
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className={browsing ? "modal-lg" : "modal-sm"}>
        <div className="flex flex-col gap-5">
          <div className="flex flex-col gap-1">
            <DialogTitle className="text-lg font-semibold">{t("projects.addProject")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t("projects.addDescription")}
            </DialogDescription>
          </div>
          <AddProjectForm
            key={session}
            autoFocus
            onAdded={() => setOpen(false)}
            onBrowsingChange={setBrowsing}
            actions={<DialogClose>{t("projects.cancel")}</DialogClose>}
          />
        </div>
      </DialogContent>
    </Dialog>
  );
}

type Source = "folder" | "git";

/**
 * De onde vem o projeto: uma pasta que já existe ou um repositório a clonar. Serve ao diálogo **Adicionar
 * projeto** e ao assistente de configuração.
 */
export function AddProjectForm(props: FormProps) {
  const { t } = useTranslation();
  const [source, setSource] = useState<Source>("folder");
  return (
    <div className="flex flex-col gap-5">
      <SegmentedControl
        aria-label={t("projects.source")}
        value={source}
        onValueChange={(value) => {
          if (!value) return;
          props.onBrowsingChange?.(false);
          setSource(value as Source);
        }}
        className="self-start text-sm"
      >
        <SegmentedControlIndicator />
        <SegmentedControlItem value="folder" className="px-3">{t("projects.source.folder")}</SegmentedControlItem>
        <SegmentedControlItem value="git" className="px-3">{t("projects.source.git")}</SegmentedControlItem>
      </SegmentedControl>
      {source === "folder"
        ? <FolderProjectForm {...props} />
        : <CloneProjectForm onAdded={props.onAdded} actions={props.actions} autoFocus />}
    </div>
  );
}

type FormProps = {
  onAdded?: (project: Project) => void;
  /** Botões antes do Salvar (o Cancelar do diálogo). */
  actions?: ReactNode;
  onBrowsingChange?: (browsing: boolean) => void;
  autoFocus?: boolean;
};

/**
 * O cadastro de uma pasta: caminho digitado, o seletor do sistema (no app) ou o navegador de pastas do
 * daemon (no navegador).
 */
function FolderProjectForm({ onAdded, actions, onBrowsingChange, autoFocus }: FormProps) {
  const { t } = useTranslation();
  const addProject = useAddProject();
  const discover = useDiscoverProjects();
  const [found, setFoundState] = useState<ProjectDiscoveryResult | null>(null);
  const setFound = (next: ProjectDiscoveryResult | null) => {
    setFoundState(next);
    onBrowsingChange?.(next !== null);
  };
  const busy = addProject.isPending || discover.isPending;
  const [path, setPath] = useState("");
  // No navegador (sem o Tauri) o seletor é o navegador de pastas do daemon; `null` = fechado.
  const [browsing, setBrowsingState] = useState<string | null>(null);
  const setBrowsing = (next: string | null) => {
    setBrowsingState(next);
    onBrowsingChange?.(next !== null);
  };
  const browseButton = useRef<HTMLButtonElement>(null);
  const [error, setError] = useState<{ key: "projects.addError" | "projects.browseError" | "projects.discoverError" | "projects.noneInside"; detail: string } | null>(null);

  const add = async (dir: string) => {
    if (!dir) return;
    setError(null);
    try {
      const project = await addProject.mutateAsync(dir);
      setPath("");
      toast.success(t("projects.added"), { description: project.path });
      onAdded?.(project);
    } catch (e) {
      setError({ key: "projects.addError", detail: e instanceof Error ? e.message : "" });
    }
  };

  const browse = async () => {
    try {
      const picked = await pickDirectory(t("projects.pickDirectory"));
      if (picked) {
        setPath(picked);
        setError(null);
        try {
          const inside = await discover.mutateAsync(picked);
          if (inside.projects.length || inside.truncated) setFound(inside);
          else await add(picked);
        } catch (e) {
          setError({ key: "projects.discoverError", detail: e instanceof Error ? e.message : "" });
        }
      }
    } catch (e) {
      setError({ key: "projects.browseError", detail: e instanceof Error ? e.message : typeof e === "string" ? e : "" });
    }
  };

  const search = async () => {
    setError(null);
    try {
      const inside = await discover.mutateAsync(path);
      if (inside.projects.length || inside.truncated) {
        setBrowsingState(null);
        setFound(inside);
      } else setError({ key: "projects.noneInside", detail: "" });
    } catch (e) {
      setError({ key: "projects.discoverError", detail: e instanceof Error ? e.message : "" });
    }
  };

  const closeBrowser = () => {
    browseButton.current?.focus();
    setBrowsing(null);
  };

  if (found) {
    return (
      <ProjectDiscovery
        result={found}
        busy={busy}
        onAdded={(projects) => {
          setPath("");
          setFound(null);
          onAdded?.(projects[0]);
        }}
        onAddFolder={() => {
          setFound(null);
          void add(found.path);
        }}
        onBack={() => setFound(null)}
      />
    );
  }

  return (
    <form className="flex flex-col gap-5" onSubmit={(e) => {
      e.preventDefault();
      if (!busy) void add(path);
    }}>
      <Field invalid={error != null}>
        <FieldLabel>{t("projects.directory")}</FieldLabel>
        <div className="flex gap-2">
          <Input
            autoFocus={autoFocus}
            value={path}
            onValueChange={setPath}
            placeholder="~/projects/my-app"
            spellCheck={false}
            className="min-w-0 flex-1 font-mono text-xs"
          />
          {canPickDirectory() ? (
            <Button type="button" onClick={() => void browse()} disabled={busy}>
              <FolderOpenIcon aria-hidden /> {t("projects.browse")}
            </Button>
          ) : (
            <Button
              ref={browseButton}
              type="button"
              aria-expanded={browsing !== null}
              onClick={() => browsing === null ? setBrowsing(path) : closeBrowser()} disabled={busy}
            >
              <FolderOpenIcon aria-hidden /> {t("projects.browse")}
            </Button>
          )}
        </div>
        {browsing !== null && (
          <FolderBrowser
            start={browsing}
            onChoose={(dir) => {
              setPath(dir);
              closeBrowser();
            }}
            onCancel={closeBrowser}
          />
        )}
        {error ? (
          <FieldError match>
            {error.detail ? t("projects.errorWithDetail", { message: t(error.key), detail: error.detail }) : t(error.key)}
          </FieldError>
        ) : <FieldDescription>{t("projects.homeHint")}</FieldDescription>}
      </Field>
      <div className="flex flex-wrap justify-end gap-2">
        {actions}
        <Button type="button" onClick={() => void search()} disabled={!path || busy} title={t("projects.discoverHint")}>
          <FolderSearchIcon aria-hidden /> {t(discover.isPending ? "projects.discovering" : "projects.discover")}
        </Button>
        <Button type="submit" disabled={!path || busy} className="bg-primary text-primary-fg border-primary">
          {t(addProject.isPending ? "projects.adding" : "projects.save")}
        </Button>
      </div>
    </form>
  );
}
