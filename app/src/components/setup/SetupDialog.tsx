import { Suspense, lazy, useEffect, useRef, useState } from "react";
import { Dialog, DialogBackdrop, DialogContent } from "@ui-sdk/react/dialog";
import { useDialogAction } from "@/lib/actions";
import { useProjects, useTasks, type Connection } from "@/lib/daemon";
import { isSetupStep, opensAlone, opensOffline, updateSetupState, useSetupState, type SetupStep } from "@/lib/setup-wizard";

const SetupWizard = lazy(() => import("./SetupWizard").then((m) => ({ default: m.SetupWizard })));

/**
 * O assistente de configuração num modal no centro da tela, com o app esmaecido atrás. Abre sozinho só na
 * primeira abertura (`opensAlone`), também com o daemon fora do ar (`opensOffline`); depois, pelo comando
 * `setup` (paleta, Configurações → Geral e o cartão Primeiros passos, que manda o passo). Fechar sem
 * concluir dispensa: ele não volta a abrir sozinho.
 */
export function SetupDialog({ connection }: { connection: Connection }) {
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<SetupStep>(SETUP_FIRST);
  const state = useSetupState();
  const projects = useProjects();
  const tasks = useTasks();
  const loaded = connection === "online" && projects.isSuccess && tasks.isSuccess;
  const alone = loaded && opensAlone(state, projects.data.length, tasks.data.length);
  // O cache diz se o daemon já mostrou projetos ou tarefas nesta sessão: aí o daemon só caiu no meio do uso.
  const known = (projects.data?.length ?? 0) > 0 || (tasks.data?.length ?? 0) > 0;
  const offline = opensOffline(state, connection === "offline") && !known;
  // Aberto sozinho só porque o daemon não respondia: se ele voltar com projetos ou tarefas, não era a
  // primeira abertura, e o assistente fecha sem marcar nada.
  const byOffline = useRef(false);
  useEffect(() => {
    if (alone) {
      byOffline.current = false;
      setOpen(true);
    } else if (offline) {
      if (!open) byOffline.current = true;
      setOpen(true);
    } else if (open && byOffline.current && loaded) {
      byOffline.current = false;
      setOpen(false);
    }
    // `open` fica de fora: fechar à mão não pode reabrir.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [alone, offline, loaded]);
  useDialogAction("help.setup", (payload) => {
    byOffline.current = false;
    setStep(isSetupStep(payload) ? payload : SETUP_FIRST);
    setOpen(true);
  });
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) updateSetupState((s) => (s.status === "new" ? { ...s, status: "dismissed" } : s));
        byOffline.current = false;
        setOpen(next);
      }}
    >
      <DialogBackdrop className="scrim-dark" />
      <DialogContent className="modal-lg h-[min(44rem,calc(100dvh-2rem))] gap-0 overflow-hidden p-0">
        {open && (
          <Suspense fallback={null}>
            <SetupWizard step={step} onStep={setStep} connection={connection} onClose={() => setOpen(false)} />
          </Suspense>
        )}
      </DialogContent>
    </Dialog>
  );
}

const SETUP_FIRST: SetupStep = "preferences";
