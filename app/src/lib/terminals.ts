import { queryOptions, useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import { api, type AgentKind, type TerminalInfo, type TerminalTarget } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { taskCommandsQuery } from "@/lib/command-results";
import { useUserSettings } from "@/lib/settings-context";

export const terminalsQuery = queryOptions({
  queryKey: ["terminals"],
  queryFn: () => api.terminals(),
  staleTime: 0,
});

/** Abre um terminal novo numa aba do painel inferior, sem sair da tela. */
export function useOpenPanelTerminal() {
  const show = useShowPanelTerminal();
  return (agent: AgentKind | null, cwd: string) => show(api.openTerminal({ agent, cwd, session_id: null, cols: 120, rows: 24 }));
}

/** O último terminal que rodou um comando de cada conversa. Só em memória: quem confere se ele serve é o daemon. */
const lastUsed = new Map<string, string>();

/**
 * Roda um comando da conversa no terminal dela e mostra a aba: a ativa, a última que a conversa usou ou outra na pasta. O
 * daemon escolhe entre as que estão livres e abre uma nova se não houver. O resultado vai ao
 * agent quando o comando acaba ou com a próxima mensagem, conforme a preferência.
 */
export function useRunInTerminal(conversation: string) {
  const show = useShowPanelTerminal();
  const qc = useQueryClient();
  const { commandResults, commandResultsWhen, messageDuringTurn } = useUserSettings();
  return async (cwd: string, command: string) => {
    const report = conversation && commandResults !== "off" ? {
      task_id: conversation, max_chars: Number(commandResults), auto: commandResultsWhen === "done", enter_turn: messageDuringTurn === "enter",
    } : null;
    const terminals = [...new Set([panel.activeTerminal(), lastUsed.get(conversation)])].filter((id) => id != null);
    const used = await show(api.runInTerminal({ cwd, command, terminals, cols: 120, rows: 24, ...(report && { report }) }));
    if (used) lastUsed.set(conversation, used.id);
    if (used && report) await qc.invalidateQueries({ queryKey: taskCommandsQuery(conversation).queryKey });
  };
}

/** Mostra na aba do painel o terminal que o daemon devolver, ou o aviso de erro. */
function useShowPanelTerminal() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  return (opening: Promise<TerminalInfo>): Promise<TerminalInfo | null> =>
    opening
      .then(async (terminal) => {
        await qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
        panel.openTerminal(terminal.id);
        return terminal;
      })
      .catch((e: Error) => {
        toast.error(t("panel.terminalError"), { description: e.message });
        return null;
      });
}

// Reaproveita o terminal vivo da mesma tarefa (ou da mesma sessão); senão abre outro e navega até ele.
export function useOpenTerminal() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async (target: TerminalTarget) => {
      const open = await api.terminals();
      const existing = target.task_id
        ? open.find((t) => t.exit_code == null && t.task_id === target.task_id)
        : target.session_id
          ? open.find(
              (t) =>
                t.exit_code == null && t.agent === target.agent && t.session_id === target.session_id,
            )
          : undefined;
      // O tamanho real chega pelo resize assim que a tela conecta.
      return existing ?? api.openTerminal({ ...target, cols: 120, rows: 32 });
    },
    onSuccess: async (terminal) => {
      await qc.invalidateQueries({ queryKey: terminalsQuery.queryKey });
      await navigate({
        to: "/terminals/$terminalId",
        params: { terminalId: terminal.id },
        search: (s) => s,
      });
    },
  });
}

export function useCloseTerminal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.closeTerminal,
    onSettled: () => qc.invalidateQueries({ queryKey: terminalsQuery.queryKey }),
  });
}
