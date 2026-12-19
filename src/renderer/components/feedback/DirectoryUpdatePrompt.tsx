import { useEffect, useRef, useState } from "react";
import type { JsonImportPreview } from "../../../shared/types/contact";
import {
  cancelDirectoryUpdate,
  confirmDirectoryUpdate,
  previewDirectoryUpdate
} from "../../services/directory-update-api";
import { useAppStore } from "../../store/useAppStore";
import { userFacingMessage } from "../../utils/backendMessage";
import { ConfirmDialog } from "./ConfirmDialog";
import { useToast } from "./ToastRegion";

interface DirectoryUpdatePromptProps {
  release: string | null;
  onDefer: () => void;
  onSkip: () => void;
  onApplied: (recorded: boolean) => void;
}

const PREVIEW_FAILED = "No se pudo preparar la actualización del directorio.";
const APPLY_FAILED = "No se pudo aplicar la actualización.";

const publishedSummary = (preview: JsonImportPreview) =>
  preview.detectedType === "combined"
    ? `${preview.recordCount} contactos y ${preview.beeperRecordCount + preview.importedBeeperRecordCount} buscas`
    : preview.detectedType === "contacts"
      ? `${preview.recordCount} contactos`
      : null;

const replacementMessage = (preview: JsonImportPreview, summary: string) => {
  let current = "el directorio actual";
  if (preview.detectedType === "contacts" && preview.currentRecordCount !== null) {
    current += ` (${preview.currentRecordCount} contactos)`;
  } else if (preview.detectedType === "combined" && preview.currentRecordCount !== null) {
    current += preview.currentBeeperRecordCount === null
      ? ` (${preview.currentRecordCount} contactos)`
      : ` (${preview.currentRecordCount} contactos y ${preview.currentBeeperRecordCount} buscas)`;
  }
  return `Se sustituirá ${current} por el publicado (${summary}). Los cambios hechos en este equipo se perderán. Antes se guardará una copia de seguridad.`;
};

export const DirectoryUpdatePrompt = ({ release, onDefer, onSkip, onApplied }: DirectoryUpdatePromptProps) => {
  const initialize = useAppStore((state) => state.initialize);
  const { pushToast } = useToast();
  const [staged, setStaged] = useState<{ release: string; preview: JsonImportPreview; summary: string } | null>(null);
  const [error, setError] = useState("");
  const [isBusy, setIsBusy] = useState(false);
  const inFlightRef = useRef(false);
  const stagedRef = useRef(staged);
  stagedRef.current = staged;

  // The release went away (applied elsewhere, skipped, changed): drop what was staged for it.
  useEffect(() => {
    if (release !== null) return;
    const pending = stagedRef.current;
    if (pending) {
      void cancelDirectoryUpdate(pending.preview.importToken).catch(() => {});
      setStaged(null);
    }
    setError("");
  }, [release]);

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

  const discard = (importToken: string) => {
    void cancelDirectoryUpdate(importToken).catch(() => {
      // The staged import expires on its own.
    });
  };

  const handleReview = () => withLock(async () => {
    setError("");
    try {
      const { release: previewed, preview } = await previewDirectoryUpdate();
      const summary = publishedSummary(preview);
      if (summary === null) {
        discard(preview.importToken);
        setError(PREVIEW_FAILED);
        return;
      }
      setStaged({ release: previewed, preview, summary });
    } catch (failure) {
      setError(userFacingMessage(failure, PREVIEW_FAILED));
    }
  });

  const handleApply = () => withLock(async () => {
    if (!staged) return;
    try {
      const result = await confirmDirectoryUpdate(staged.release, staged.preview.importToken);
      initialize(result.result);
      setStaged(null);
      onApplied(!result.recordFailed);
      pushToast(result.recordFailed
        ? { type: "error", message: "Directorio actualizado, pero no se pudo registrar la versión. Puede volver a ofrecerse." }
        : { type: "success", message: "Directorio actualizado." });
    } catch (failure) {
      setStaged(null);
      setError(userFacingMessage(failure, APPLY_FAILED));
    }
  });

  const handleLater = () => {
    if (staged) discard(staged.preview.importToken);
    setStaged(null);
    setError("");
    onDefer();
  };

  const handleSkip = () => {
    setError("");
    onSkip();
  };

  return (
    <>
      <ConfirmDialog
        isOpen={release !== null && staged === null}
        title="Actualización del directorio disponible"
        message="Hay una versión nueva del directorio publicada. Puedes revisarla ahora o más tarde. Si eliges «Más tarde», volveremos a avisarte en unas 12 horas."
        confirmLabel={error ? "Reintentar" : "Revisar actualización"}
        cancelLabel="Más tarde"
        confirmDisabled={isBusy}
        cancelDisabled={isBusy}
        busyMessage={isBusy ? "Preparando la actualización…" : undefined}
        focusOnRecover="confirm"
        onConfirm={() => { void handleReview(); }}
        onCancel={handleLater}
      >
        {error ? <p role="alert" className="mb-3 text-sm text-rose-700">{error}</p> : null}
        <button
          type="button"
          onClick={handleSkip}
          disabled={isBusy}
          className="focus-ring text-sm font-medium text-slate-700 underline disabled:opacity-60"
        >
          Omitir esta versión
        </button>
      </ConfirmDialog>
      <ConfirmDialog
        isOpen={staged !== null}
        title="Revisar actualización del directorio"
        message={staged ? replacementMessage(staged.preview, staged.summary) : ""}
        confirmLabel="Aplicar actualización"
        cancelLabel="Más tarde"
        isDestructive={true}
        confirmDisabled={isBusy}
        cancelDisabled={isBusy}
        busyMessage={isBusy ? "Aplicando la actualización…" : undefined}
        dismissOnBackdrop={false}
        onConfirm={() => { void handleApply(); }}
        onCancel={handleLater}
      />
    </>
  );
};
