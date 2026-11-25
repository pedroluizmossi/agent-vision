import { memo } from "react";
import { useTranslation } from "react-i18next";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";

export const CriteriaField = memo(function CriteriaField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation();
  return (
    <Field>
      <FieldLabel>{t("delegate.criteria")}</FieldLabel>
      <Textarea rows={3} value={value} onValueChange={onChange} placeholder={t("delegate.criteriaPlaceholder")} />
      <FieldDescription>{t("delegate.criteriaHint")}</FieldDescription>
    </Field>
  );
});
