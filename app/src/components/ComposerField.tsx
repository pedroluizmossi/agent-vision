import { useState, type ReactNode, type Ref } from "react";
import { Textarea } from "@ui-sdk/react/textarea";
import type { AgentKind, Bot } from "@/api";
import type { MenuCommand } from "@/lib/slash-commands";
import type { ContextDraft } from "./ContextChips";
import { AddMenu, MESSAGE_FIELD, MessageBox, useFileMention, type AttachmentDraft, type useHistoryKeys } from "./ComposerParts";
import { useSlashCommands } from "./SlashCommandPicker";

/** O mesmo campo antes e depois de criar a conversa. O formulário decide o destino e a ação de envio. */
export function ComposerField({
  agent, projectId, bots, commands = [], context, draft, text, setText, keys,
  label, placeholder, error, disabled = false, readOnly, inputRef, onTyping,
  toolbar, end, children,
}: {
  agent: AgentKind;
  projectId?: string;
  bots?: Bot[];
  commands?: readonly MenuCommand[];
  context: ContextDraft;
  draft: AttachmentDraft;
  text: string;
  setText: (value: string) => void;
  keys: ReturnType<typeof useHistoryKeys>;
  label: string;
  placeholder: string;
  error: string | null;
  disabled?: boolean;
  readOnly: boolean;
  inputRef?: Ref<HTMLTextAreaElement>;
  onTyping?: () => void;
  toolbar?: ReactNode;
  end: ReactNode;
  children?: ReactNode;
}) {
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const slash = useSlashCommands(agent, commands, text, setText, inputRef, anchor);
  const mention = useFileMention(projectId, text, setText, slash.ref, bots, context, anchor);
  return (
    <MessageBox
      draft={draft}
      label={label}
      error={error}
      text={text}
      top={context.chips}
      start={
        <>
          <AddMenu draft={draft} trigger={setAnchor} disabled={disabled} onReference={mention.show} onCommands={slash.show} />
          {!disabled && <>{toolbar}{mention.picker}{slash.picker}</>}
        </>
      }
      end={end}
    >
      {children}
      <Textarea
        ref={mention.ref}
        autoResize
        submitShortcut="enter"
        value={text}
        onValueChange={(value) => {
          mention.detect(value);
          slash.detect(value);
          keys.onChange(value);
          if (value.trim()) onTyping?.();
        }}
        onBlur={mention.onBlur}
        onKeyDown={keys.onKeyDown}
        onPaste={draft.onPaste}
        disabled={disabled}
        readOnly={readOnly}
        placeholder={placeholder}
        className={MESSAGE_FIELD}
      />
    </MessageBox>
  );
}
