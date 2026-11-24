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
  ref?: Ref<CodeEditorHandle>;
}

function Field({ label, value, readOnly, onChange, onSave, ref }: Omit<Common, "uri"> & { value: string }) {
  const area = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle(ref, () => ({
    selectedLines() {
      const el = area.current;
      if (!el || el.selectionStart === el.selectionEnd) return null;
      const line = (index: number) => el.value.slice(0, index).split("\n").length;
      return [line(el.selectionStart), line(el.selectionEnd - 1)];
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
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
          event.preventDefault();
          onSave();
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
