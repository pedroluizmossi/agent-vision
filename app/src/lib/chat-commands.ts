// Os comandos da conversa que o agent-vision atende (ADR 0125): `/av:fix`, os dos workflows do usuário e os dos plugins. A lista é do
// daemon, e quem os roda também: a mensagem vai como as outras, e ele a reconhece antes da CLI.
import { useQuery } from "@tanstack/react-query";
import { api, type AgentKind, type ChatCommand } from "@/api";
import i18n from "@/lib/i18n";
import type { MenuCommand } from "@/lib/slash-commands";
import { WORKFLOWS_KEY } from "@/lib/workflows";

/** Dentro da chave dos workflows: gravar um deles muda a lista. */
export const CHAT_COMMANDS_KEY = [...WORKFLOWS_KEY, "chat-commands"] as const;

export const useChatCommands = (task: string, enabled: boolean) =>
  useQuery({ queryKey: [...CHAT_COMMANDS_KEY, task], queryFn: () => api.chatCommands(task), enabled, retry: false, staleTime: 60_000 });

/** Os que a CLI disse ter neste projeto, para o menu antes de a conversa informar os dela. */
export const useKnownCommands = (projectId: string | undefined, agent: AgentKind, enabled: boolean) =>
  useQuery({
    queryKey: ["known-commands", projectId, agent], queryFn: () => api.projectCommands(projectId ?? "", agent), enabled: enabled && !!projectId, retry: false,
    staleTime: 5 * 60_000,
  });

/** Sem o que só faz sentido com uma conversa: não há o que compactar antes da primeira mensagem. */
export const forNewChat = (commands: readonly MenuCommand[]) => commands.filter((command) => !["compact", "context", "clear"].includes(command.name));

const BUILT_IN = ["fix", "optimize", "review"] as const;
const builtIn = (name: string) => BUILT_IN.find((id) => name === `av:${id}`);

/** O título no idioma do app, nos que vêm com ele; senão, o de quem escreveu o comando. */
export function commandTitle(name: string, title: string): string {
  const id = builtIn(name);
  // Um workflow do usuário pode tomar o lugar do que vem com o app, com outro título.
  return id && title === i18n.t(`chatCommand.${id}.title`, { lng: "pt-BR" }) ? i18n.t(`chatCommand.${id}.title`) : title;
}

/** O comando como o menu o mostra: com um problema, é ele que aparece no lugar da descrição. */
export function menuCommand(command: ChatCommand): MenuCommand {
  const id = command.source.kind === "app" ? builtIn(command.name) : undefined;
  const title = id ? i18n.t(`chatCommand.${id}.title`) : command.title;
  const about = id ? i18n.t(`chatCommand.${id}.description`) : command.description;
  return { name: command.name, skill: false, own: true, description: command.problem ?? (about ? `${title}: ${about}` : title) };
}
