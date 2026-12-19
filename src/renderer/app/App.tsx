import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { Outlet } from "react-router";
import { isRecoveryBootstrap } from "../../shared/types/contact";
import type { ImportContactsResult, JsonImportPreview, ResetContactsResult } from "../../shared/types/contact";
import { ConfirmDialog } from "../components/feedback/ConfirmDialog";
import { DirectoryUpdatePrompt } from "../components/feedback/DirectoryUpdatePrompt";
import { ErrorBoundary } from "../components/feedback/ErrorBoundary";
import { LoadingStatus } from "../components/feedback/LoadingStatus";
import { PathDisplay } from "../components/feedback/PathDisplay";
import { StatePanel } from "../components/feedback/StatePanel";
import { AppShell } from "../components/layout/AppShell";
import { useToast } from "../components/feedback/ToastRegion";
import { useDirectoryUpdateCheck } from "../hooks/useDirectoryUpdateCheck";
import { useAppStore } from "../store/useAppStore";
import { userFacingMessage } from "../utils/backendMessage";
import { toCompactToastMessage } from "../utils/toastMessage";

const AUTO_BACKUP_FAILURE_MESSAGE =
  "No se pudo crear la copia de seguridad automática. Revisa el espacio en disco y los permisos de la carpeta de copias, o crea una copia manual desde Ajustes.";

const RecoveryPanel = () => {
  const { recovery, settings, initialize, initializeRecovery } = useAppStore();
  const [isImporting, setIsImporting] = useState(false);
  const [isResetting, setIsResetting] = useState(false);
  const [isRestoringPaths, setIsRestoringPaths] = useState(false);
  const [isResetDialogOpen, setIsResetDialogOpen] = useState(false);
  const [jsonPreview, setJsonPreview] = useState<JsonImportPreview | null>(null);
  const resetConfirmInFlightRef = useRef(false);
  const jsonConfirmInFlightRef = useRef(false);
  const { pushToast } = useToast();

  if (!recovery) {
    return null;
  }

  const applyRecoveredData = (payload: ImportContactsResult | ResetContactsResult) => {
    initialize({
      contacts: payload.contacts,
      settings: payload.settings
    });
  };

  const handleImportJson = async () => {
    try {
      setIsImporting(true);
      const response = await window.hospitalDirectory.pickAndImportDataset();
      if (response.kind === "cancelled") {
        return;
      }
      if (response.kind !== "json-preview") {
        if (response.kind === "csv-preview") {
          void window.hospitalDirectory.cancelCsvImportPreview(response.preview.importToken);
        }
        throw new Error("Selecciona una copia JSON válida para recuperar el directorio.");
      }
      if (response.preview.detectedType !== "contacts" && response.preview.detectedType !== "combined") {
        void window.hospitalDirectory.cancelJsonImport(response.preview.importToken);
        throw new Error("El JSON seleccionado no contiene un directorio para recuperar.");
      }
      setJsonPreview(response.preview);
    } catch (error) {
      pushToast({
        type: "error",
        message: toCompactToastMessage(error, "No se pudo importar una copia JSON válida.")
      });
    } finally {
      setIsImporting(false);
    }
  };

  const handleConfirmJsonImport = async () => {
    if (!jsonPreview || jsonConfirmInFlightRef.current) return;
    jsonConfirmInFlightRef.current = true;
    try {
      setIsImporting(true);
      const result = await window.hospitalDirectory.confirmJsonImport(jsonPreview.importToken);
      if (result.kind === "contacts-import" || result.kind === "combined-import") {
        applyRecoveredData(result.result);
        return;
      }
      throw new Error("El JSON seleccionado no contiene un directorio para recuperar.");
    } catch (error) {
      pushToast({ type: "error", message: toCompactToastMessage(error, "No se pudo importar una copia JSON válida.") });
    } finally {
      jsonConfirmInFlightRef.current = false;
      setIsImporting(false);
      setJsonPreview(null);
    }
  };

  const cancelJsonImport = () => {
    if (jsonPreview) void window.hospitalDirectory.cancelJsonImport(jsonPreview.importToken);
    setJsonPreview(null);
  };

  const handleResetDataset = async () => {
    if (resetConfirmInFlightRef.current) {
      return;
    }

    resetConfirmInFlightRef.current = true;
    setIsResetDialogOpen(false);

    try {
      setIsResetting(true);
      const result = await window.hospitalDirectory.resetDataset();
      applyRecoveredData(result);
    } catch (error) {
      pushToast({
        type: "error",
        message: toCompactToastMessage(error, "No se pudo restablecer el directorio vacío.")
      });
    } finally {
      setIsResetting(false);
      resetConfirmInFlightRef.current = false;
    }
  };

  const handleRestoreManagedPaths = async () => {
    try {
      setIsRestoringPaths(true);
      const defaults = await window.hospitalDirectory.getSettingsDefaults();
      await window.hospitalDirectory.saveSettings({
        editorName: settings?.editorName ?? defaults.editorName,
        dataFilePath: defaults.dataFilePath,
        backupDirectoryPath: defaults.backupDirectoryPath,
        updateSourcePath: settings?.updateSourcePath,
        ui: settings?.ui ?? defaults.ui
      });

      const payload = await window.hospitalDirectory.getBootstrapData();

      if (isRecoveryBootstrap(payload)) {
        initializeRecovery(payload.recovery, payload.settings);
        return;
      }

      initialize(payload);
    } catch (error) {
      pushToast({
        type: "error",
        message: toCompactToastMessage(error, "No se pudieron restaurar las rutas gestionadas.")
      });
    } finally {
      setIsRestoringPaths(false);
    }
  };

  return (
    <section aria-busy={isImporting || isResetting || isRestoringPaths} className="mx-auto max-w-3xl rounded-3xl border border-amber-200 bg-white p-8 shadow-panel">
      <p className="text-sm font-semibold uppercase tracking-[0.22em] text-amber-700">Recuperación obligatoria</p>
      <h2 className="mt-3 text-3xl font-semibold text-scs-blueDark">No se puede abrir el directorio actual</h2>
      <p className="mt-4 text-sm text-slate-700">{recovery.message}</p>
      {recovery.details && <p className="mt-2 text-sm text-slate-600">{recovery.details}</p>}
      <div className="mt-5 rounded-2xl bg-slate-50 p-4 text-sm text-slate-700">
        <p className="font-semibold text-scs-blueDark">Archivo afectado</p>
        <PathDisplay path={recovery.contactsFilePath} className="mt-1" />
      </div>

      <div className="mt-6 grid gap-3 sm:grid-cols-3">
        <button
          type="button"
          onClick={() => void handleImportJson()}
          disabled={isImporting || isResetting || isRestoringPaths}
          className="rounded-2xl bg-scs-blue px-5 py-4 text-sm font-semibold text-white disabled:opacity-60"
        >
          {isImporting ? "Importando JSON…" : "Importar JSON válido"}
        </button>
        <button
          type="button"
          onClick={() => setIsResetDialogOpen(true)}
          disabled={isImporting || isResetting || isRestoringPaths}
          className="rounded-2xl border border-slate-300 px-5 py-4 text-sm font-semibold text-slate-800 disabled:opacity-60"
        >
          {isResetting ? "Restableciendo…" : "Restablecer directorio vacío"}
        </button>
        <button
          type="button"
          onClick={() => void handleRestoreManagedPaths()}
          disabled={isImporting || isResetting || isRestoringPaths}
          className="rounded-2xl border border-amber-300 bg-amber-50 px-5 py-4 text-sm font-semibold text-amber-900 disabled:opacity-60"
        >
          {isRestoringPaths ? "Restaurando rutas…" : "Usar rutas gestionadas"}
        </button>
      </div>

      <ConfirmDialog
        isOpen={jsonPreview !== null}
        title="Revisar copia JSON"
        message={jsonPreview ? `${jsonPreview.fileName}: ${jsonPreview.detectedType === "contacts" ? `${jsonPreview.recordCount} contactos` : jsonPreview.detectedType === "combined" ? `${jsonPreview.recordCount} contactos y ${jsonPreview.beeperRecordCount + jsonPreview.importedBeeperRecordCount} buscas` : "este tipo de JSON no recupera el directorio"}.` : ""}
        confirmLabel="Importar copia"
        cancelLabel="Cancelar"
        isDestructive={true}
        confirmDisabled={isImporting}
        cancelDisabled={isImporting}
        busyMessage="Importando la copia JSON…"
        onConfirm={() => { void handleConfirmJsonImport(); }}
        onCancel={cancelJsonImport}
      />
      <ConfirmDialog
        isOpen={isResetDialogOpen}
        title="Restablecer directorio vacío"
        message="Antes se guardará una copia de seguridad de los datos de la agenda y después se restablecerá un directorio vacío. ¿Quieres continuar?"
        confirmLabel="Restablecer directorio vacío"
        cancelLabel="Cancelar"
        isDestructive={true}
        onConfirm={() => {
          void handleResetDataset();
        }}
        onCancel={() => setIsResetDialogOpen(false)}
      />
    </section>
  );
};

export const App = () => {
  const {
    recovery,
    isLoading,
    bootstrapError,
    bootstrapHelp,
    ensureBootstrapLoaded
  } = useAppStore();
  const setAutoBackupFailure = useAppStore((state) => state.setAutoBackupFailure);
  const { pushToast } = useToast();
  const bootstrapErrorTitleRef = useRef<HTMLHeadingElement>(null);
  const isDataBridgeUnavailable = typeof window.hospitalDirectory?.getBootstrapData !== "function";
  // Wait for the bootstrap so a first launch has its settings file before the first check.
  const directoryUpdate = useDirectoryUpdateCheck(
    isTauri() && !isDataBridgeUnavailable && !isLoading && !bootstrapError && !recovery
  );

  useEffect(() => {
    void ensureBootstrapLoaded();
  }, [ensureBootstrapLoaded]);

  useEffect(() => {
    if (typeof window.hospitalDirectory?.onAutoBackupFailure !== "function") {
      return;
    }

    return window.hospitalDirectory.onAutoBackupFailure(({ message }) => {
      // Internal backend errors are English diagnostics: keep them out of the
      // toast and in the console; a Spanish backend sentence is shown as-is.
      const userMessage = userFacingMessage(message, "");
      if (!userMessage) console.error("Automatic backup failed:", message);
      const failureMessage = toCompactToastMessage(new Error(userMessage), AUTO_BACKUP_FAILURE_MESSAGE);
      // Outlives the toast: Settings shows it until a later backup succeeds. Only the
      // Spanish reason is kept (empty for internal errors); the banner adds the next step.
      setAutoBackupFailure({ message: toCompactToastMessage(new Error(userMessage), ""), failedAt: new Date().toISOString() });
      pushToast({ type: "error", message: failureMessage });
    });
  }, [pushToast, setAutoBackupFailure]);

  // Moves focus to the boot error heading as soon as it mounts — this is the
  // most critical error screen in the app (nothing else can render without a
  // successful bootstrap), so it should not rely on the user noticing it visually.
  useEffect(() => {
    if (bootstrapError) {
      bootstrapErrorTitleRef.current?.focus();
    }
  }, [bootstrapError]);

  if (bootstrapError) {
    return (
      <AppShell navigationDisabled={isDataBridgeUnavailable}>
        <StatePanel
          role="alert"
          title="No se pudieron cargar los datos"
          titleRef={bootstrapErrorTitleRef}
          message={bootstrapError}
          action={
            <>
              {bootstrapHelp ? <p className="mb-4 text-sm text-slate-500">{bootstrapHelp}</p> : null}
              {!isDataBridgeUnavailable ? (
                <button
                  type="button"
                  onClick={() => {
                    void ensureBootstrapLoaded();
                  }}
                  className="rounded-full bg-scs-blue px-5 py-3 text-sm font-semibold text-white"
                >
                  Reintentar
                </button>
              ) : null}
            </>
          }
        />
      </AppShell>
    );
  }

  if (isLoading) {
    return (
      <AppShell>
        <LoadingStatus message="Cargando datos locales…" />
      </AppShell>
    );
  }

  if (recovery) {
    return (
      <AppShell isRecoveryMode>
        <RecoveryPanel />
      </AppShell>
    );
  }

  return (
    <AppShell>
      <ErrorBoundary>
        <Outlet />
      </ErrorBoundary>
      <DirectoryUpdatePrompt
        release={directoryUpdate.release}
        onDefer={directoryUpdate.defer}
        onSkip={directoryUpdate.skip}
        onApplied={directoryUpdate.markApplied}
      />
    </AppShell>
  );
};
