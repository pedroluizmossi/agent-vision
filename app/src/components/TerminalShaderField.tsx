import { useDeferredValue, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { MAX_SHADER_LENGTH, SHADER_PRESETS, shaderError } from "@/lib/terminal-shader";
import { defineControl } from "@/lib/control-actions";

const terminalShaderExampleAction = defineControl("terminalShaderField.terminalShaderExample", "settings.terminalShaderExample");


/** Código do shader personalizado do terminal, com o erro de compilação logo abaixo. */
export function TerminalShaderField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation();
  // Compila numa tela à parte; a versão adiada não trava a digitação.
  const code = useDeferredValue(value);
  const error = useMemo(() => (code.trim() ? shaderError(code) : null), [code]);

  return (
    <Field>
      <FieldLabel>{t("settings.terminalShaderCode")}</FieldLabel>
      <Textarea
        value={value}
        maxLength={MAX_SHADER_LENGTH}
        spellCheck={false}
        rows={12}
        placeholder="void mainImage(out vec4 fragColor, in vec2 fragCoord) { ... }"
        className="font-mono text-xs"
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      <FieldDescription>{t("settings.terminalShaderCodeDescription")}</FieldDescription>
      {error && (
        <pre role="alert" className="text-failed max-h-32 overflow-auto text-xs whitespace-pre-wrap">
          {error}
        </pre>
      )}
      <div>
        <Button {...terminalShaderExampleAction.button(() => onChange(SHADER_PRESETS.crt))}>{t("settings.terminalShaderExample")}</Button>
      </div>
    </Field>
  );
}
