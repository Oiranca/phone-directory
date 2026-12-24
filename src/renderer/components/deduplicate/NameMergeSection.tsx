import { useId, useState } from "react";
import type { NameMergeCounts, NameMergePreview } from "../../../shared/schemas/name-merge.schema";
import { useToast } from "../feedback/ToastRegion";
import { ConfirmDialog } from "../feedback/ConfirmDialog";
import { useAppStore } from "../../store/useAppStore";
import { DIFFERING_FIELD_LABELS } from "../../utils/differingFieldLabels";
import { rejectionText } from "../../utils/toastMessage";

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** What the backend says in Spanish about a failed merge; any other rejection gets the fallback. */
const KNOWN_REASONS = [
  "Los contactos han cambiado desde la vista previa. Vuelve a preparar la unión.",
  "Los contactos guardados no tienen un formato válido.",
  "No se pudieron leer los contactos guardados. No se ha cambiado nada.",
  "No se pudo crear la copia de seguridad. No se ha cambiado nada.",
  "No se pudieron guardar los contactos. La copia de seguridad se hizo justo antes.",
  "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada.",
  "Otra operación está guardando contactos. Inténtalo de nuevo."
];

const reasonOf = (error: unknown, fallback: string) => {
  const reason = rejectionText(error).trim();
  return KNOWN_REASONS.includes(reason) ? reason : fallback;
};

const previewMessage = (preview: NameMergePreview) => {
  const removed = preview.removedCount === 1 ? "se quita 1 contacto" : `se quitan ${preview.removedCount} contactos`;
  const target = preview.groupCount === 1 ? "al contacto que se queda" : "a los contactos que se quedan";
  const added = preview.addedPhoneCount === 0 ? "no se añaden teléfonos" : `${preview.addedPhoneCount === 1 ? "se añade 1 teléfono" : `se añaden ${preview.addedPhoneCount} teléfonos`} ${target}`;
  return `${plural(preview.groupCount, "nombre repetido", "nombres repetidos")}: ${removed} y ${added}. Antes se guarda una copia de seguridad.`;
};

const resultMessage = (counts: NameMergeCounts) => {
  const names = counts.groupCount === 1 ? "Se unió 1 nombre repetido" : `Se unieron ${counts.groupCount} nombres repetidos`;
  const removed = counts.removedCount === 1 ? "se quitó 1 contacto" : `se quitaron ${counts.removedCount} contactos`;
  const added = counts.addedPhoneCount === 0 ? "no se añadieron teléfonos" : counts.addedPhoneCount === 1 ? "se añadió 1 teléfono" : `se añadieron ${counts.addedPhoneCount} teléfonos`;
  return `${names}: ${removed} y ${added}.`;
};

const fieldLabel = (field: string) => DIFFERING_FIELD_LABELS[field] ?? field;

/**
 * Merges every group of stored cards that share name, service and department.
 * The backend previews first; nothing is written until the dialog is confirmed.
 */
export const NameMergeSection = ({ onMerged, hasDismissedPairs }: { onMerged: () => void; hasDismissedPairs: () => boolean }) => {
  const { pushToast } = useToast();
  const setContacts = useAppStore((state) => state.setContacts);
  const [preview, setPreview] = useState<NameMergePreview | null>(null);
  const [isPreviewing, setIsPreviewing] = useState(false);
  const [isMerging, setIsMerging] = useState(false);
  const [nothingToMerge, setNothingToMerge] = useState(false);
  const [mentionsDismissed, setMentionsDismissed] = useState(false);
  const titleId = useId();
  const listId = useId();

  const handlePreview = async () => {
    // Not `disabled`: the button keeps the focus while it searches.
    if (isPreviewing) return;
    setIsPreviewing(true);
    setNothingToMerge(false);
    try {
      const result = await window.hospitalDirectory.previewNameMerge();
      if (result.groupCount === 0) {
        setNothingToMerge(true);
      } else {
        setMentionsDismissed(hasDismissedPairs());
        setPreview(result);
      }
    } catch (error) {
      pushToast({ type: "error", message: reasonOf(error, "No se pudo preparar la unión. Inténtalo de nuevo.") });
    } finally {
      setIsPreviewing(false);
    }
  };

  const handleConfirm = async () => {
    if (!preview || isMerging) return;
    setIsMerging(true);
    try {
      const result = await window.hospitalDirectory.confirmNameMerge(preview.fingerprint);
      setContacts(result.contacts);
      setPreview(null);
      pushToast({ type: "success", message: resultMessage(result) });
      onMerged();
    } catch (error) {
      setPreview(null);
      pushToast({ type: "error", message: reasonOf(error, "No se pudieron unir los contactos. Inténtalo de nuevo.") });
    } finally {
      setIsMerging(false);
    }
  };

  const lostFields = preview ? [...new Set(preview.differingGroups.flatMap((group) => group.fields))].map(fieldLabel) : [];

  return (
    <section aria-labelledby={titleId} className="rounded-3xl bg-white p-5 shadow-panel">
      <h2 id={titleId} className="text-xl font-semibold text-scs-blueDark">Unir contactos con el mismo nombre, servicio y departamento</h2>
      <p className="mt-1 text-sm text-slate-600">
        Junta en un solo contacto los que ya están guardados con el mismo nombre, servicio y departamento, con todos sus teléfonos.
      </p>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => void handlePreview()}
          aria-disabled={isPreviewing}
          className="focus-ring touch-target rounded-2xl bg-scs-blue px-4 py-2 text-sm font-semibold text-white transition hover:bg-scs-blueDark aria-disabled:cursor-not-allowed aria-disabled:opacity-60"
        >
          Unir por nombre, servicio y departamento
        </button>
        <p role="status" className="text-sm text-slate-600">
          {isPreviewing ? "Buscando contactos que unir…" : nothingToMerge ? "No hay contactos que unir: ningún contacto con servicio y teléfono repite el nombre, servicio y departamento de otro." : ""}
        </p>
      </div>

      <ConfirmDialog
        isOpen={preview !== null}
        title="Unir contactos con el mismo nombre, servicio y departamento"
        message={preview ? previewMessage(preview) : ""}
        confirmLabel="Unir"
        cancelLabel="Cancelar"
        isDestructive
        onConfirm={() => void handleConfirm()}
        onCancel={() => setPreview(null)}
        confirmDisabled={isMerging}
        cancelDisabled={isMerging}
        busyMessage="Uniendo contactos…"
      >
        {preview && (
          <div>
            {mentionsDismissed && (
              <p className="text-sm text-slate-700">Los contactos marcados como distintos también se unen si coinciden en nombre, servicio y departamento.</p>
            )}
            {preview.differingGroups.length > 0 && (
              <>
                <p role="alert" className="mt-3 rounded-2xl bg-amber-50 p-3 text-sm font-medium text-amber-900">
                  {plural(preview.differingGroupCount, "nombre tiene", "nombres tienen")} datos que no coinciden entre sus contactos. Al unir se pierden: {lostFields.join(", ")}.
                </p>
                <h3 id={listId} className="mt-3 text-sm font-semibold text-slate-700">Nombres con datos que no coinciden</h3>
                <ul aria-labelledby={listId} tabIndex={0} className="focus-ring mt-1 max-h-48 space-y-2 overflow-y-auto rounded-2xl border border-slate-200 p-3 text-sm text-slate-700">
                  {preview.differingGroups.map((group, index) => (
                    <li key={`${group.displayName}-${index}`} className="break-words">
                      <span className="font-medium">{group.displayName}</span> ({plural(group.cardCount, "contacto", "contactos")}): distinto en {group.fields.map(fieldLabel).join(", ")}
                    </li>
                  ))}
                </ul>
                <p className="mt-2 text-sm text-slate-700">Se conserva el dato del contacto que se queda.</p>
              </>
            )}
          </div>
        )}
      </ConfirmDialog>
    </section>
  );
};
