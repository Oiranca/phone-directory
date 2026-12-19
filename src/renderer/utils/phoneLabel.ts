// Labels that are file names or short/long-number nomenclature are not shown next to a number.
const HIDDEN_LABEL = /^(telefonos\.json|corto|largo)$/i;

export const getVisiblePhoneLabel = (label: string | undefined) =>
  label !== undefined && HIDDEN_LABEL.test(label.trim()) ? undefined : label;
