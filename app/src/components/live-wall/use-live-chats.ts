import { usePersistentState } from "@/hooks/use-persistent-state";
import { changeChats, chatSize, type CardChatState, type SavedChat, type SavedChats } from "@/lib/live-chats";

/** Os mini chats do Canvas. `shown` são as tarefas na tela, e `onChange` avisa antes de o tamanho de um cartão mudar. */
export function useLiveChats(shown: ReadonlySet<string>, beside: string | undefined, onChange: (id: string) => void) {
  const [saved, setSaved] = usePersistentState<SavedChats>("av.live.chats", {}, 300);
  const change = (ids: readonly string[], next: Partial<SavedChat>) => setSaved((old) => changeChats(old, ids, next, shown, Date.now()));
  const one = (id: string, next: Partial<SavedChat>) => {
    onChange(id);
    change([id], next);
  };
  const isOpen = (id: string) => saved[id]?.open === true;
  return {
    saved,
    isOpen,
    of: (id: string): CardChatState => ({
      open: isOpen(id), size: chatSize(saved[id]), beside: beside === id,
      toggle: () => one(id, { open: !isOpen(id) }),
      resize: ({ w, h }) => one(id, chatSize({ w, h })),
      reset: () => one(id, { w: undefined, h: undefined }),
    }),
    setOpen: (ids: readonly string[], open: boolean) => change(ids, { open }),
  };
}
