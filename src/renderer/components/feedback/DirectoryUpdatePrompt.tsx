import { useRef, useState } from "react";
import type { JsonImportPreview } from "../../../shared/types/contact";
import { confirmDirectoryUpdate, previewDirectoryUpdate } from "../../services/directory-update-api";
import { useAppStore } from "../../store/useAppStore";
import { toCompactToastMessage } from "../../utils/toastMessage";
import { ConfirmDialog } from "./ConfirmDialog";
import { useToast } from "./ToastRegion";

interface DirectoryUpdatePromptProps {
  release: string | null;
  onDefer: () => void;
  onApplied: () => void;
}

const describePreview = (preview: JsonImportPreview) => {
  if (preview.detectedType === "contacts") return `${preview.recordCount} contactos`;
  if (preview.detectedType === "combined") {
    return `${preview.recordCount} contactos y ${preview.beeperRecordCount + preview.importedBeeperRecordCount} buscas`;
  }
  return null;
};

export const DirectoryUpdatePrompt = ({ release, onDefer, onApplied }: DirectoryUpdatePromptProps) => {
  const initialize = useAppStore((state) => state.initialize);
  const { pushToast } = useToast();
  const [staged, setStaged] = useState<{ release: string; preview: JsonImportPreview } | null>(null);
  const [isBusy, setIsBusy] = useState(false);
  const inFlightRef = useRef(false);

  const withLock = async (work: () => Promise<void>) => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    setIsBusy(true);
    try {
      await work();
    } finally {
      inFlightRef.current = false;
      setIsBusy(false);
    }
  };

  const handleReview = () => withLock(async () => {
    try {
      setStaged(await previewDirectoryUpdate());
    } catch (error) {
      pushToast({ type: "error", message: toCompactToastMessage(error, "No se pudo preparar la actualización del directorio.") });
      onDefer();
    }
  });

  const discardStaged = () => {
    if (staged) void window.hospitalDirectory.cancelJsonImport(staged.preview.importToken);
    setStaged(null);
  };

  const handleApply = () => withLock(async () => {
    if (!staged) return;
    try {
      const result = await confirmDirectoryUpdate(staged.release, staged.preview.importToken);
      if (result.kind !== "contacts-import" && result.kind !== "combined-import") {
        throw new Error("El archivo publicado no contiene un directorio.");
      }
      initialize(result.result);
      setStaged(null);
      onApplied();
      pushToast({ type: "success", message: "Directorio actualizado." });
    } catch (error) {
      pushToast({ type: "error", message: toCompactToastMessage(error, "No se pudo aplicar la actualización del directorio.") });
      setStaged(null);
      onDefer();
    }
  });

  const summary = staged ? describePreview(staged.preview) : null;

  return (
    <>
      <ConfirmDialog
        isOpen={release !== null && staged === null}
        title="Actualización del directorio disponible"
        message="Hay una versión nueva del directorio publicada. Puedes revisarla ahora o dejarlo para la próxima comprobación."
        confirmLabel="Revisar actualización"
        cancelLabel="Más tarde"
        confirmDisabled={isBusy}
        cancelDisabled={isBusy}
        busyMessage="Preparando la actualización…"
        onConfirm={() => { void handleReview(); }}
        onCancel={onDefer}
      />
      <ConfirmDialog
        isOpen={staged !== null}
        title="Revisar actualización del directorio"
        message={summary
          ? `${staged?.preview.fileName}: ${summary}. Antes de aplicarla se guardará una copia de seguridad.`
          : "El archivo publicado no contiene un directorio y no se puede aplicar."}
        confirmLabel="Aplicar actualización"
        cancelLabel="Más tarde"
        isDestructive={true}
        confirmDisabled={isBusy || summary === null}
        cancelDisabled={isBusy}
        busyMessage="Aplicando la actualización…"
        onConfirm={() => { void handleApply(); }}
        onCancel={() => { discardStaged(); onDefer(); }}
      />
    </>
  );
};
