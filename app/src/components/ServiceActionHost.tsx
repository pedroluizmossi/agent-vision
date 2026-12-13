import { Suspense, lazy, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { TrashIcon } from "lucide-react";
import type { Service } from "@/api";
import { useActionHandler } from "@/lib/actions";
import { serviceOf } from "@/lib/actions/services";
import { useProjects } from "@/lib/daemon";
import { hasProcess, selectService, useDeleteService } from "@/lib/services";

// O editor carrega só quando alguém pede, como a própria janela Serviços.
const ServiceDialog = lazy(() => import("@/components/ServiceDialog").then((m) => ({ default: m.ServiceDialog })));

/** Quem executa editar e apagar serviço (`lib/actions/services.ts`), montado uma vez no shell. */
export function ServiceActionHost() {
  const [editing, setEditing] = useState<Service>();
  const [deleting, setDeleting] = useState<Service>();
  useActionHandler("services.edit", (ctx) => {
    const service = serviceOf(ctx);
    if (!service) return false;
    setEditing(service);
  });
  useActionHandler("services.delete", (ctx) => {
    const service = serviceOf(ctx);
    if (!service) return false;
    setDeleting(service);
  });
  return <>
    {editing && <EditService key={editing.id} service={editing} close={() => setEditing(undefined)} />}
    {deleting && <DeleteService key={deleting.id} service={deleting} close={() => setDeleting(undefined)} />}
  </>;
}

function EditService({ service, close }: { service: Service; close: () => void }) {
  const projects = useProjects().data ?? [];
  return (
    <Suspense fallback={null}>
      <ServiceDialog open onOpenChange={(open) => { if (!open) close(); }} service={service} projects={projects}
        projectId={null} onSaved={(saved) => selectService(saved.id)} />
    </Suspense>
  );
}

function DeleteService({ service, close }: { service: Service; close: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteService();
  const title = t("services.deleteTitle", { name: service.name });
  return (
    <AlertDialog open onOpenChange={(open) => { if (!open) close(); }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{title}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg flex flex-col gap-2 text-sm">
          <span>{t("services.deleteDescription")}</span>
          {hasProcess(service.status) && <span className="text-failed">{t("services.deleteRunning")}</span>}
        </AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("services.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={title}
            onClick={() => remove.mutate(service, { onSuccess: close })}>
            <TrashIcon aria-hidden /> {t("services.delete")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
