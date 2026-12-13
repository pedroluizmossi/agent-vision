import { useEffect } from "react";
import { useTargetHandler } from "@/lib/action-host";
import { invalidateActions } from "@/lib/actions";
import { cliLinkOf, type CliLinkTarget } from "@/lib/actions/cli-links";
import { CLI_CHANGE_KEY, useSetCliLink, useSetCliSessionHooks, useSetCliSkill } from "@/lib/connections";
import { usePendingVariables } from "@/lib/mutation-state";

/**
 * Quem executa as mudanças nas CLIs (`lib/actions/cli-links.ts`), montado uma vez no shell. Uma de cada vez: com
 * uma em andamento, todas ficam desligadas. A recusa aparece no bloco das CLIs (`CliLinksBlock`).
 */
export function CliLinkActionHost() {
  const setLink = useSetCliLink();
  const setSkill = useSetCliSkill();
  const setHooks = useSetCliSessionHooks();
  const busy = usePendingVariables(CLI_CHANGE_KEY).length > 0;
  useEffect(() => { invalidateActions(); }, [busy]);
  const of = ({ cli }: CliLinkTarget) => ({ agent: cli.agent, account: cli.account });
  const quiet = () => undefined;
  const free = () => !busy;
  useTargetHandler("cli.relink", cliLinkOf, (target) => setLink.mutateAsync({ ...of(target), on: true }).catch(quiet), free);
  useTargetHandler("cli.link", cliLinkOf, (target) => setLink.mutateAsync({ ...of(target), on: !target.cli.linked }).catch(quiet), free);
  useTargetHandler("cli.skill", cliLinkOf, (target) => setSkill.mutateAsync({ ...of(target), on: true }).catch(quiet), free);
  useTargetHandler("cli.skillRemove", cliLinkOf, (target) => setSkill.mutateAsync({ ...of(target), on: false }).catch(quiet), free);
  useTargetHandler("cli.hooks", cliLinkOf, (target) =>
    setHooks.mutateAsync({ ...of(target), on: !target.cli.session_hooks }).catch(quiet), free);
  return null;
}
