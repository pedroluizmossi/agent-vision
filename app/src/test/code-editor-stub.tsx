// O Monaco precisa de layout, canvas e workers que o jsdom não tem. Nos testes, o editor vira
// um campo de texto com a mesma interface; o diff mostra o original e o modificado.
import { useImperativeHandle, useRef, type Ref } from "react";
import type { CodeEditorHandle } from "@/components/CodeEditor";

interface Common {
  uri: string;
  label: string;
  readOnly: boolean;
  onChange: (text: string) => void;
  onSave: () => void;
  ask?: { label: string; run: () => void };
  ref?: Ref<CodeEditorHandle>;
}

function Field({ label, value, readOnly, onChange, onSave, ask, ref }: Omit<Common, "uri"> & { value: string }) {
  const area = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle(ref, () => ({
    selectedLines() {
      const el = area.current;
      if (!el || el.selectionStart === el.selectionEnd) return null;
      const line = (index: number) => el.value.slice(0, index).split("\n").length;
      return [line(el.selectionStart), line(el.selectionEnd - 1)];
    },
    snippet() {
      const el = area.current;
      if (!el) return null;
      const line = (index: number) => el.value.slice(0, index).split("\n").length;
      const start = line(el.selectionStart);
      const end = el.selectionStart === el.selectionEnd ? start : line(el.selectionEnd - 1);
      return { start, end, text: el.value.split("\n").slice(start - 1, end).join("\n") };
    },
  }), []);
  return (
    <textarea
      ref={area}
      aria-label={label}
      value={value}
      readOnly={readOnly}
      onChange={(event) => onChange(event.target.value)}
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "s") {
          event.preventDefault();
          onSave();
        }
        // Mesmo atalho da ação do Monaco.
        if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "a" && ask) {
          event.preventDefault();
          ask.run();
        }
      }}
    />
  );
}

export function CodeEditor({ uri: _uri, ...props }: Common & { value: string }) {
  return <Field {...props} />;
}

export function CodeDiff({ uri: _uri, original, modified, ...props }: Common & { original: string; modified: string }) {
  return (
    <div>
      <pre data-testid="diff-original">{original}</pre>
      <Field {...props} value={modified} />
    </div>
  );
}

export function disposeModel(_uri: string) {}
