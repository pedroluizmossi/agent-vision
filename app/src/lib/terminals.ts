import { queryOptions, useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { api, type TerminalTarget } from "@/api";

export const terminalsQuery = queryOptions({
  queryKey: ["terminals"],
  queryFn: () => api.terminals(),
  staleTime: 0,
});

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
