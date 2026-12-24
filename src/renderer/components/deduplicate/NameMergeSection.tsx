import { useId, useState } from "react";
import type { NameMergePreview } from "../../../shared/schemas/name-merge.schema";
import { useToast } from "../feedback/ToastRegion";
import { ConfirmDialog } from "../feedback/ConfirmDialog";
import { useAppStore } from "../../store/useAppStore";
import { DIFFERING_FIELD_LABELS } from "../../utils/differingFieldLabels";
import { rejectionText } from "../../utils/toastMessage";

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

const reasonOf = (error: unknown, fallback: string) => rejectionText(error).trim() || fallback;

/**
 * Merges every group of stored cards that share name, service and department.
 * The backend previews first; nothing is written until the dialog is confirmed.
 */
export const NameMergeSection = ({ onMerged }: { onMerged: () => void }) => {
  const { pushToast } = useToast();
  const setContacts = useAppStore((state) => state.setContacts);
  const [preview, setPreview] = useState<NameMergePreview | null>(null);
  const [isPreviewing, setIsPreviewing] = useState(false);
  const [isMerging, setIsMerging] = useState(false);
  const [nothingToMerge, setNothingToMerge] = useState(false);
  const titleId = useId();
  const listId = useId();

  const handlePreview = async () => {
    setIsPreviewing(true);
    setNothingToMerge(false);
    try {
      const result = await window.hospitalDirectory.previewNameMerge();
      if (result.groupCount === 0) {
        setNothingToMerge(true);
      } else {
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
      pushToast({
        type: "success",
        message: `Se unieron ${plural(result.groupCount, "grupo", "grupos")}: ${plural(result.removedCount, "tarjeta menos", "tarjetas menos")} y ${plural(result.addedPhoneCount, "teléfono añadido", "teléfonos añadidos")}.`
      });
      onMerged();
    } catch (error) {
      setPreview(null);
      pushToast({ type: "error", message: reasonOf(error, "No se pudieron unir las tarjetas. No se ha cambiado nada.") });
    } finally {
      setIsMerging(false);
    }
  };

  return (
    <section aria-labelledby={titleId} className="rounded-3xl bg-white p-5 shadow-panel">
      <h2 id={titleId} className="text-xl font-semibold text-scs-blueDark">Unir tarjetas con el mismo nombre y servicio</h2>
      <p className="mt-1 text-sm text-slate-600">
        Junta en una sola tarjeta las que ya están guardadas con el mismo nombre, servicio y departamento, con todos sus teléfonos.
      </p>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => void handlePreview()}
          disabled={isPreviewing}
          aria-busy={isPreviewing}
          className="focus-ring touch-target rounded-2xl bg-scs-blue px-4 py-2 text-sm font-semibold text-white transition hover:bg-scs-blueDark disabled:cursor-not-allowed disabled:opacity-60"
        >
          Unir por nombre y servicio
        </button>
        {(isPreviewing || nothingToMerge) && (
          <p role="status" className="text-sm text-slate-600">
            {isPreviewing ? "Buscando tarjetas que unir…" : "No hay tarjetas que unir."}
          </p>
        )}
      </div>

      <ConfirmDialog
        isOpen={preview !== null}
        title="Unir tarjetas por nombre y servicio"
        message={preview ? `${plural(preview.groupCount, "grupo", "grupos")}: ${plural(preview.removedCount, "tarjeta desaparece", "tarjetas desaparecen")} y ${plural(preview.addedPhoneCount, "teléfono se añade", "teléfonos se añaden")}. Antes de unir se hace una copia de seguridad.` : ""}
        confirmLabel="Unir"
        cancelLabel="Cancelar"
        isDestructive
        onConfirm={() => void handleConfirm()}
        onCancel={() => setPreview(null)}
        confirmDisabled={isMerging}
        cancelDisabled={isMerging}
        busyMessage="Uniendo tarjetas…"
      >
        {preview && preview.differingGroups.length > 0 && (
          <div>
            <p role="alert" className="rounded-2xl bg-amber-50 p-3 text-sm font-medium text-amber-900">
              {plural(preview.differingGroupCount, "grupo tiene", "grupos tienen")} datos distintos en las tarjetas que desaparecen.
              Se conserva el dato de la tarjeta que se queda y los demás se pierden.
            </p>
            <h3 id={listId} className="mt-3 text-sm font-semibold text-slate-700">Grupos con datos distintos</h3>
            <ul aria-labelledby={listId} tabIndex={0} className="focus-ring mt-1 max-h-48 space-y-2 overflow-y-auto rounded-2xl border border-slate-200 p-3 text-sm text-slate-700">
              {preview.differingGroups.map((group, index) => (
                <li key={`${group.displayName}-${index}`} className="break-words">
                  <span className="font-medium">{group.displayName}</span> ({plural(group.cardCount, "tarjeta", "tarjetas")}): distinto en{" "}
                  {group.fields.map((field) => DIFFERING_FIELD_LABELS[field] ?? field).join(", ")}
                </li>
              ))}
            </ul>
          </div>
        )}
      </ConfirmDialog>
    </section>
  );
};
