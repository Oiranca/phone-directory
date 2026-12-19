import { useEffect, useState } from "react";
import { useAppStore } from "../../store/useAppStore";
import { toCompactToastMessage } from "../../utils/toastMessage";
import { useToast } from "./ToastRegion";

/**
 * Fixed notice for an automatic backup that failed. The toast is gone in
 * seconds; this stays until a backup newer than the failure exists, whether
 * made from here, from the backup card or by the next automatic run.
 */
export const AutoBackupFailureBanner = () => {
  const failure = useAppStore((state) => state.autoBackupFailure);
  const clearFailure = useAppStore((state) => state.clearAutoBackupFailure);
  const { pushToast } = useToast();
  const [isCreating, setIsCreating] = useState(false);
  const [retryError, setRetryError] = useState("");
  const failedAt = failure?.failedAt;

  useEffect(() => {
    if (!failedAt) return;
    let cancelled = false;
    void window.hospitalDirectory.listBackups().then((backups) => {
      const failedTime = new Date(failedAt).getTime();
      if (!cancelled && backups.some((backup) => new Date(backup.createdAt).getTime() > failedTime)) {
        clearFailure();
      }
    }).catch(() => undefined);
    return () => { cancelled = true; };
  }, [failedAt, clearFailure]);

  if (!failure) return null;

  const retry = async () => {
    setIsCreating(true);
    setRetryError("");
    try {
      await window.hospitalDirectory.createBackup();
      clearFailure();
      pushToast({ type: "success", message: "Copia de seguridad creada." });
    } catch (error) {
      setRetryError(`No se pudo crear la copia ahora. ${toCompactToastMessage(error, "")}`.trim());
    } finally {
      setIsCreating(false);
    }
  };

  return (
    <div role="alert" className="rounded-3xl border border-red-300 bg-red-50 p-5 text-red-950">
      <p className="text-lg font-semibold">La copia de seguridad automática ha fallado</p>
      {failure.message && <p className="mt-2 text-sm">{failure.message}</p>}
      <p className="mt-1 text-sm">Libera espacio o revisa los permisos de la carpeta de copias y crea una copia ahora.</p>
      <p className="mt-1 text-sm">Este aviso desaparece cuando se cree una copia correctamente.</p>
      {retryError && <p className="mt-3 text-sm font-semibold">{retryError}</p>}
      <button
        type="button"
        onClick={() => void retry()}
        disabled={isCreating}
        className="focus-ring mt-4 rounded-2xl bg-red-800 px-4 py-2 text-sm font-semibold text-white disabled:opacity-60"
      >
        {isCreating ? "Creando copia…" : "Crear copia ahora"}
      </button>
    </div>
  );
};
