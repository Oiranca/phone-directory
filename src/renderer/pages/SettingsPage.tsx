import { ChangeEvent, useEffect, useRef, useState } from "react";
import { AutoBackupFailureBanner } from "../components/feedback/AutoBackupFailureBanner";
import { LoadingStatus } from "../components/feedback/LoadingStatus";
import { StatusBanner } from "../components/feedback/StatusBanner";
import { useToast } from "../components/feedback/ToastRegion";
import { DataManagementSection } from "../components/settings/DataManagementSection";
import { useAppStore } from "../store/useAppStore";
import { useDirectoryUpdateStatus } from "../store/useDirectoryUpdateStatus";
import { clearSkippedDirectoryUpdate, type DirectoryUpdateCheck } from "../services/directory-update-api";
import { toCompactToastMessage } from "../utils/toastMessage";
import { updateSourceRejection, validateUpdateSourcePath } from "../utils/updateSourcePath";

const clampInteger = (value: string, minimum: number, maximum: number) => {
  const parsed = Math.trunc(Number(value));

  if (!Number.isFinite(parsed)) {
    return minimum;
  }

  return Math.min(maximum, Math.max(minimum, parsed));
};

const checkStatusText = (result: DirectoryUpdateCheck) => {
  switch (result.status) {
    case "not-configured": return "no hay un archivo de actualizaciones configurado.";
    case "unavailable": return "no se pudo leer el archivo de actualizaciones.";
    case "up-to-date": return "el directorio está al día.";
    case "available": return "hay una actualización disponible.";
    case "deferred": return "actualización pospuesta; volveremos a avisarte en unas 12 horas.";
    case "skipped": return "versión omitida.";
  }
};

export const SettingsPage = () => {
  const { settings, setSettings, ensureBootstrapLoaded } = useAppStore();
  const { pushToast } = useToast();
  const [editorName, setEditorName] = useState("");
  const [hasEditorDraft, setHasEditorDraft] = useState(false);
  const [dataFilePath, setDataFilePath] = useState("");
  const [backupDirectoryPath, setBackupDirectoryPath] = useState("");
  const [updateSourcePath, setUpdateSourcePath] = useState("");
  const [isBrowsingUpdateSource, setIsBrowsingUpdateSource] = useState(false);
  // The client-side check and the backend's rejection are separate so that
  // leaving the field cannot clear a rejection the user has not yet fixed.
  const [updateSourceError, setUpdateSourceError] = useState("");
  const [updateSourceRejected, setUpdateSourceRejected] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [sourceFocusRequest, setSourceFocusRequest] = useState(0);
  const sourceInputRef = useRef<HTMLInputElement>(null);
  const lastCheck = useDirectoryUpdateStatus((state) => state.lastCheck);
  const [managedDefaults, setManagedDefaults] = useState<null | {
    dataFilePath: string;
    backupDirectoryPath: string;
  }>(null);
  const [autoBackupEnabled, setAutoBackupEnabled] = useState(false);
  const [autoBackupTrigger, setAutoBackupTrigger] = useState<"launch" | "intervalHours" | "editCount">("launch");
  const [autoBackupIntervalHours, setAutoBackupIntervalHours] = useState("2");
  const [autoBackupEditCountThreshold, setAutoBackupEditCountThreshold] = useState("10");
  const [autoBackupRetentionCount, setAutoBackupRetentionCount] = useState("5");
  const [isBrowsingDataFile, setIsBrowsingDataFile] = useState(false);
  const [isBrowsingBackupDir, setIsBrowsingBackupDir] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isResettingPaths, setIsResettingPaths] = useState(false);
  const [saveError, setSaveError] = useState("");

  useEffect(() => {
    void ensureBootstrapLoaded();
  }, [ensureBootstrapLoaded]);

  // A bad source inside the collapsed "Avanzado" section must be seen and reachable.
  useEffect(() => {
    if (sourceFocusRequest > 0) sourceInputRef.current?.focus();
  }, [sourceFocusRequest]);

  useEffect(() => {
    if (!settings) {
      return;
    }

    setEditorName(settings.editorName);
    setHasEditorDraft(false);
    setDataFilePath(settings.dataFilePath);
    setBackupDirectoryPath(settings.backupDirectoryPath);
    setUpdateSourcePath(settings.updateSourcePath ?? "");
    setUpdateSourceError("");
    setUpdateSourceRejected("");
    setAutoBackupEnabled(settings.ui.autoBackup.enabled);
    setAutoBackupTrigger(settings.ui.autoBackup.trigger);
    setAutoBackupIntervalHours(String(settings.ui.autoBackup.intervalHours));
    setAutoBackupEditCountThreshold(String(settings.ui.autoBackup.editCountThreshold));
    setAutoBackupRetentionCount(String(settings.ui.autoBackup.retentionCount));
    setSaveError("");
  }, [settings]);

  useEffect(() => {
    if (!settings || managedDefaults) {
      return;
    }

    let isCancelled = false;

    void window.hospitalDirectory.getSettingsDefaults()
      .then((defaults) => {
        if (isCancelled) {
          return;
        }

        setManagedDefaults({
          dataFilePath: defaults.dataFilePath,
          backupDirectoryPath: defaults.backupDirectoryPath
        });
      })
      .catch(() => {
        // Keep the form usable even if managed defaults cannot be hydrated in the background.
      });

    return () => {
      isCancelled = true;
    };
  }, [managedDefaults, settings]);

  if (!settings) {
    return <LoadingStatus message="Cargando configuración…" className="rounded-3xl bg-white p-6 shadow-panel" busy />;
  }

  const shownSourceError = updateSourceError || updateSourceRejected;
  const isBrowsingAny = isBrowsingDataFile || isBrowsingBackupDir || isBrowsingUpdateSource;
  const retentionCount = Number(autoBackupRetentionCount);
  const retentionError = Number.isInteger(retentionCount) && retentionCount >= 1 && retentionCount <= 5
    ? ""
    : "Indica un número entero entre 1 y 5.";
  const isDirty =
    (hasEditorDraft && editorName !== settings.editorName) ||
    dataFilePath !== settings.dataFilePath ||
    backupDirectoryPath !== settings.backupDirectoryPath ||
    updateSourcePath !== (settings.updateSourcePath ?? "") ||
    autoBackupEnabled !== settings.ui.autoBackup.enabled ||
    autoBackupTrigger !== settings.ui.autoBackup.trigger ||
    autoBackupIntervalHours !== String(settings.ui.autoBackup.intervalHours) ||
    autoBackupEditCountThreshold !== String(settings.ui.autoBackup.editCountThreshold) ||
    autoBackupRetentionCount !== String(settings.ui.autoBackup.retentionCount);

  const handleEditorNameChange = (event: ChangeEvent<HTMLInputElement>) => {
    setEditorName(event.target.value);
    setHasEditorDraft(true);
    setSaveError("");
  };

  const handleDataFilePathChange = (event: ChangeEvent<HTMLInputElement>) => {
    setDataFilePath(event.target.value);
    setSaveError("");
  };

  const handleBackupDirectoryPathChange = (event: ChangeEvent<HTMLInputElement>) => {
    setBackupDirectoryPath(event.target.value);
    setSaveError("");
  };

  const handleAutoBackupEnabledChange = (event: ChangeEvent<HTMLInputElement>) => {
    setAutoBackupEnabled(event.target.checked);
    setSaveError("");
  };

  const handleReset = () => {
    setEditorName(settings.editorName);
    setHasEditorDraft(false);
    setDataFilePath(settings.dataFilePath);
    setBackupDirectoryPath(settings.backupDirectoryPath);
    setUpdateSourcePath(settings.updateSourcePath ?? "");
    setUpdateSourceError("");
    setUpdateSourceRejected("");
    setAutoBackupEnabled(settings.ui.autoBackup.enabled);
    setAutoBackupTrigger(settings.ui.autoBackup.trigger);
    setAutoBackupIntervalHours(String(settings.ui.autoBackup.intervalHours));
    setAutoBackupEditCountThreshold(String(settings.ui.autoBackup.editCountThreshold));
    setAutoBackupRetentionCount(String(settings.ui.autoBackup.retentionCount));
    setSaveError("");
  };

  const handleBrowseDataFile = async () => {
    setIsBrowsingDataFile(true);
    try {
      const picked = await window.hospitalDirectory.browseForPath("dataFile");
      if (picked) {
        setDataFilePath(picked);
        setSaveError("");
      }
    } catch (error) {
      const message = toCompactToastMessage(error, "No se pudo abrir el selector de archivo.");
      setSaveError(message);
      pushToast({ type: "error", message });
    } finally {
      setIsBrowsingDataFile(false);
    }
  };

  const handleBrowseBackupDir = async () => {
    setIsBrowsingBackupDir(true);
    try {
      const picked = await window.hospitalDirectory.browseForPath("backupDirectory");
      if (picked) {
        setBackupDirectoryPath(picked);
        setSaveError("");
      }
    } catch (error) {
      const message = toCompactToastMessage(error, "No se pudo abrir el selector de carpeta.");
      setSaveError(message);
      pushToast({ type: "error", message });
    } finally {
      setIsBrowsingBackupDir(false);
    }
  };

  const handleBrowseUpdateSource = async () => {
    setIsBrowsingUpdateSource(true);
    try {
      const picked = await window.hospitalDirectory.browseForPath("dataFile");
      if (picked) {
        setUpdateSourcePath(picked);
        setUpdateSourceError(validateUpdateSourcePath(picked));
        setSaveError("");
      }
    } catch (error) {
      const message = toCompactToastMessage(error, "No se pudo abrir el selector de archivo.");
      setSaveError(message);
      pushToast({ type: "error", message });
    } finally {
      setIsBrowsingUpdateSource(false);
    }
  };

  const handleResetPathsToDefaults = async () => {
    setIsResettingPaths(true);

    try {
      const defaults = managedDefaults ?? await window.hospitalDirectory.getSettingsDefaults();
      setManagedDefaults({
        dataFilePath: defaults.dataFilePath,
        backupDirectoryPath: defaults.backupDirectoryPath
      });
      setSaveError("");
      setDataFilePath(defaults.dataFilePath);
      setBackupDirectoryPath(defaults.backupDirectoryPath);
      pushToast({
        type: "success",
        message: "Rutas gestionadas listas para guardar."
      });
    } catch (error) {
      const message = toCompactToastMessage(error, "No se pudieron cargar las rutas gestionadas.");
      setSaveError(message);
      pushToast({
        type: "error",
        message
      });
    } finally {
      setIsResettingPaths(false);
    }
  };

  const handleReviewSkipped = async () => {
    try {
      await clearSkippedDirectoryUpdate();
      useDirectoryUpdateStatus.getState().checkNow();
    } catch (error) {
      pushToast({ type: "error", message: toCompactToastMessage(error, "No se pudo volver a ofrecer la actualización.") });
    }
  };

  const revealUpdateSource = () => {
    setAdvancedOpen(true);
    setSourceFocusRequest((request) => request + 1);
  };

  const handleSave = async () => {
    if (!isDirty || retentionError) {
      return;
    }

    const sourceChanged = updateSourcePath.trim() !== (settings.updateSourcePath ?? "");
    const sourceError = validateUpdateSourcePath(updateSourcePath);
    setUpdateSourceError(sourceError);
    if (sourceError) {
      revealUpdateSource();
      return;
    }

    setIsSaving(true);
    setSaveError("");
    setUpdateSourceRejected("");

    const normalizedAutoBackupSettings = {
      enabled: autoBackupEnabled,
      trigger: autoBackupTrigger,
      intervalHours: clampInteger(autoBackupIntervalHours, 1, 168),
      editCountThreshold: clampInteger(autoBackupEditCountThreshold, 1, 1000),
      retentionCount
    };

    try {
      const saved = await window.hospitalDirectory.saveSettings({
        editorName,
        dataFilePath,
        backupDirectoryPath,
        // Sent only when it changed: "" clears a saved source, an absent key keeps it.
        ...(sourceChanged ? { updateSourcePath: updateSourcePath.trim() } : {}),
        ui: {
          // The "Mostrar inactivos al iniciar" UI toggle was removed
          // along with the Inactivo feature. showInactiveByDefault is left as
          // inert dead config in the schema (see project decision) — preserve
          // whatever value is already persisted rather than exposing it here.
          showInactiveByDefault: settings.ui.showInactiveByDefault,
          autoBackup: normalizedAutoBackupSettings
        }
      });
      setSettings(saved);
      pushToast({
        type: "success",
        message: "Configuración guardada."
      });
      if (sourceChanged) {
        useDirectoryUpdateStatus.getState().checkNow();
      }
    } catch (error) {
      const sourceRejection = updateSourceRejection(error);
      if (sourceRejection) {
        setUpdateSourceRejected(sourceRejection);
        revealUpdateSource();
      } else {
        setSaveError(toCompactToastMessage(error, "No se pudo guardar la configuración."));
      }
    } finally {
      setIsSaving(false);
    }
  };

  const canOfferManagedReset = Boolean(
    saveError &&
    managedDefaults &&
    /ruta|carpeta|archivo|backups/i.test(saveError) &&
    (
      dataFilePath !== managedDefaults.dataFilePath ||
      backupDirectoryPath !== managedDefaults.backupDirectoryPath
    )
  );

  return (
    <section aria-labelledby="settings-page-title" className="space-y-6">
      <h2 id="settings-page-title" className="sr-only">Configuración</h2>
      <AutoBackupFailureBanner />
      {/* Tailwind 4's space-y no longer adds a top gap after the absolute sr-only heading. */}
      <section className="mt-6 rounded-3xl bg-white p-6 shadow-panel">
        <div>
          <h3 className="break-words text-xl font-semibold text-scs-blueDark">Configuración básica</h3>
          <p className="mt-2 max-w-2xl text-sm text-slate-600">
            Define quién firma los cambios locales y cómo debe arrancar el directorio cuando se vuelva a abrir.
          </p>

          <div className="mt-6 space-y-4">
            <div>
              <label htmlFor="settings-editor-name" className="block text-sm font-semibold text-slate-700">Nombre del editor</label>
              <input
                id="settings-editor-name"
                type="text"
                value={editorName}
                onChange={handleEditorNameChange}
                placeholder="Ej. Turno mañana"
                aria-describedby="settings-editor-name-hint"
                className="mt-2 w-full rounded-2xl border border-slate-200 bg-white px-4 py-3 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
              />
              <p id="settings-editor-name-hint" className="mt-2 text-xs text-slate-500">
                Se usa en auditoría, importaciones CSV y futuras exportaciones.
              </p>
            </div>

            {/* "Copia de seguridad automática" compacted into a single tight
                row-group — the toggle, schedule and retention all share one row on
                wider screens instead of being spread across separate stacked blocks. */}
            <div className="rounded-2xl border border-slate-200 bg-slate-50 p-4">
              <div className="flex items-start gap-3">
                <input
                  id="settings-autobackup-enabled"
                  type="checkbox"
                  checked={autoBackupEnabled}
                  onChange={handleAutoBackupEnabledChange}
                  aria-describedby="settings-autobackup-enabled-desc"
                  className="mt-1 h-4 w-4 rounded-sm border-slate-300 text-scs-blue focus-visible:ring-scs-blue"
                />
                <div className="min-w-0">
                  <label htmlFor="settings-autobackup-enabled" className="block text-sm font-semibold text-slate-700">Activar copia de seguridad automática</label>
                  <p id="settings-autobackup-enabled-desc" className="mt-1 text-sm text-slate-600">
                    Crea copias automáticas en segundo plano para reducir el riesgo entre copias de seguridad manuales.
                  </p>
                </div>
              </div>

              <div className="mt-3 grid gap-3 sm:grid-cols-3">
                <div>
                  <label htmlFor="settings-autobackup-trigger" className="block text-xs font-semibold text-slate-700">Cuándo crear la copia de seguridad automática</label>
                  <select
                    id="settings-autobackup-trigger"
                    value={autoBackupTrigger}
                    onChange={(event) => {
                      setAutoBackupTrigger(event.target.value as "launch" | "intervalHours" | "editCount");
                      setSaveError("");
                    }}
                    disabled={!autoBackupEnabled}
                    className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20 disabled:opacity-60"
                  >
                    <option value="launch">Al abrir la app</option>
                    <option value="intervalHours">Cada N horas</option>
                    <option value="editCount">Cada N ediciones</option>
                  </select>
                </div>

                {autoBackupEnabled && autoBackupTrigger === "intervalHours" ? (
                  <div>
                    <label htmlFor="settings-autobackup-interval-hours" className="block text-xs font-semibold text-slate-700">Horas entre copias de seguridad automáticas</label>
                    <input
                      id="settings-autobackup-interval-hours"
                      type="number"
                      min={1}
                      max={168}
                      step={1}
                      value={autoBackupIntervalHours}
                      onChange={(event) => {
                        setAutoBackupIntervalHours(event.target.value);
                        setSaveError("");
                      }}
                      className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                    />
                  </div>
                ) : null}

                {autoBackupEnabled && autoBackupTrigger === "editCount" ? (
                  <div>
                    <label htmlFor="settings-autobackup-edit-count" className="block text-xs font-semibold text-slate-700">Ediciones entre copias de seguridad automáticas</label>
                    <input
                      id="settings-autobackup-edit-count"
                      type="number"
                      min={1}
                      max={1000}
                      step={1}
                      value={autoBackupEditCountThreshold}
                      onChange={(event) => {
                        setAutoBackupEditCountThreshold(event.target.value);
                        setSaveError("");
                      }}
                      className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                    />
                  </div>
                ) : null}

                <div>
                  <label htmlFor="settings-autobackup-retention" className="block text-xs font-semibold text-slate-700">Copias de seguridad que se conservan</label>
                  <input
                    id="settings-autobackup-retention"
                    type="number"
                    min={1}
                    max={5}
                    step={1}
                    value={autoBackupRetentionCount}
                    onChange={(event) => {
                      setAutoBackupRetentionCount(event.target.value);
                      setSaveError("");
                    }}
                    aria-describedby={retentionError
                      ? "settings-autobackup-retention-hint settings-autobackup-retention-error"
                      : "settings-autobackup-retention-hint"}
                    aria-invalid={Boolean(retentionError)}
                    className="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                  />
                  <p id="settings-autobackup-retention-hint" className="mt-1 text-base text-slate-600 sm:text-sm">
                    De 1 a 5 copias por tipo: contactos, buscas, configuración y automáticas.
                  </p>
                  {retentionError ? <p id="settings-autobackup-retention-error" role="alert" className="mt-1 text-base text-rose-700 sm:text-sm">{retentionError}</p> : null}
                </div>
              </div>
            </div>

            {/* The raw data-file/backup-folder path fields are technical
                and almost never touched day-to-day on this shared workstation, so
                they are folded away behind a collapsed "Avanzado" disclosure rather
                than shown prominently. The underlying settings values are untouched
                — this only hides the editing UI, it never resets or clears them. */}
            <details
              open={advancedOpen}
              onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}
              className="rounded-2xl border border-slate-200 bg-white"
            >
              <summary className="focus-ring cursor-pointer select-none rounded-2xl px-4 py-3 text-sm font-semibold text-slate-700">
                Avanzado
              </summary>
              <div className="space-y-5 border-t border-slate-200 p-4">
                <div>
                  <label htmlFor="settings-data-file-path" className="block text-sm font-semibold text-slate-700">Ruta del archivo de datos</label>
                  <div className="mt-2 flex flex-col gap-2 sm:flex-row">
                    <input
                      id="settings-data-file-path"
                      type="text"
                      value={dataFilePath}
                      onChange={handleDataFilePathChange}
                      placeholder="/ruta/al/directorio/contacts.json"
                      aria-describedby="settings-data-file-path-hint"
                      className="min-w-0 flex-1 rounded-2xl border border-slate-200 bg-white px-4 py-3 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                    />
                    <button
                      type="button"
                      onClick={() => void handleBrowseDataFile()}
                      disabled={isBrowsingAny || isSaving || isResettingPaths}
                      aria-label={isBrowsingDataFile ? "Examinando archivos…" : "Seleccionar archivo de datos"}
                      aria-busy={isBrowsingDataFile}
                      className="focus-ring shrink-0 rounded-2xl border border-slate-200 bg-slate-50 px-4 py-3 text-sm font-medium text-slate-700 shadow-xs transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-60"
                    >
                      {isBrowsingDataFile ? "Examinando…" : "Examinar"}
                    </button>
                  </div>
                  <p id="settings-data-file-path-hint" className="mt-2 text-xs text-slate-500">
                    Debe ser una ruta absoluta hacia un archivo `.json` nuevo dentro de una carpeta existente y con permisos de escritura.
                  </p>
                </div>

                <div>
                  <label htmlFor="settings-backup-directory-path" className="block text-sm font-semibold text-slate-700">Ruta de la carpeta de copias de seguridad</label>
                  <div className="mt-2 flex flex-col gap-2 sm:flex-row">
                    <input
                      id="settings-backup-directory-path"
                      type="text"
                      value={backupDirectoryPath}
                      onChange={handleBackupDirectoryPathChange}
                      placeholder="/ruta/a/la/carpeta/copia-de-seguridad"
                      aria-describedby="settings-backup-directory-path-hint"
                      className="min-w-0 flex-1 rounded-2xl border border-slate-200 bg-white px-4 py-3 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                    />
                    <button
                      type="button"
                      onClick={() => void handleBrowseBackupDir()}
                      disabled={isBrowsingAny || isSaving || isResettingPaths}
                      aria-label="Seleccionar carpeta de copias de seguridad"
                      aria-busy={isBrowsingBackupDir}
                      className="focus-ring shrink-0 rounded-2xl border border-slate-200 bg-slate-50 px-4 py-3 text-sm font-medium text-slate-700 shadow-xs transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-60"
                    >
                      {isBrowsingBackupDir ? "Examinando…" : "Examinar"}
                    </button>
                  </div>
                  <p id="settings-backup-directory-path-hint" className="mt-2 text-xs text-slate-500">
                    Debe ser una ruta absoluta. La carpeta debe existir y permitir lectura y escritura para crear copias de seguridad.
                  </p>
                </div>

                <div>
                  <label htmlFor="settings-update-source-path" className="block text-sm font-semibold text-slate-700">Archivo de actualizaciones del directorio</label>
                  <div className="mt-2 flex flex-col gap-2 sm:flex-row">
                    <input
                      id="settings-update-source-path"
                      ref={sourceInputRef}
                      type="text"
                      value={updateSourcePath}
                      onChange={(event) => {
                        setUpdateSourcePath(event.target.value);
                        setUpdateSourceError("");
                        setUpdateSourceRejected("");
                        setSaveError("");
                      }}
                      onBlur={() => setUpdateSourceError(validateUpdateSourcePath(updateSourcePath))}
                      placeholder="/ruta/compartida/directorio-publicado.json"
                      aria-invalid={Boolean(shownSourceError)}
                      aria-describedby={shownSourceError
                        ? "settings-update-source-path-hint settings-update-source-path-error"
                        : "settings-update-source-path-hint"}
                      className="min-w-0 flex-1 rounded-2xl border border-slate-200 bg-white px-4 py-3 text-sm text-slate-900 shadow-xs outline-hidden transition focus-visible:border-scs-blue focus-visible:ring-2 focus-visible:ring-scs-blue/20"
                    />
                    <button
                      type="button"
                      onClick={() => void handleBrowseUpdateSource()}
                      disabled={isBrowsingAny || isSaving || isResettingPaths}
                      aria-busy={isBrowsingUpdateSource}
                      className="focus-ring shrink-0 rounded-2xl border border-slate-200 bg-slate-50 px-4 py-3 text-sm font-medium text-slate-700 shadow-xs transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-60"
                    >
                      {isBrowsingUpdateSource ? "Examinando…" : <>Examinar<span className="sr-only"> archivo de actualizaciones</span></>}
                    </button>
                  </div>
                  <p id="settings-update-source-path-hint" className="mt-2 text-xs text-slate-500">
                    Opcional. Ruta absoluta a un archivo .json publicado fuera de la carpeta de copias de seguridad. Déjalo vacío para no buscar actualizaciones.
                  </p>
                  {/* The slot keeps its height so an error does not shift the content below. */}
                  <div className="mt-1 min-h-5">
                    {shownSourceError ? (
                      <p id="settings-update-source-path-error" role="alert" className="text-sm text-rose-700">{shownSourceError}</p>
                    ) : null}
                  </div>
                  {lastCheck ? (
                    <p role="status" className="mt-2 text-xs text-slate-600">
                      Última comprobación {new Date(lastCheck.at).toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" })}: {checkStatusText(lastCheck.result)}
                    </p>
                  ) : null}
                  {lastCheck?.result.status === "skipped" ? (
                    <button
                      type="button"
                      onClick={() => void handleReviewSkipped()}
                      className="focus-ring mt-2 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-100"
                    >
                      Revisar ahora
                    </button>
                  ) : null}
                </div>
              </div>
            </details>
          </div>

          {saveError ? (
            <div className="mt-6">
              <StatusBanner
                type="error"
                title="No se pudo guardar la configuración"
                message={saveError}
              />
              {canOfferManagedReset ? (
                <button
                  type="button"
                  onClick={() => void handleResetPathsToDefaults()}
                  disabled={isSaving || isResettingPaths}
                  className="focus-ring rounded-full border border-rose-300 bg-white px-4 py-2 text-sm font-semibold text-rose-700 disabled:cursor-not-allowed disabled:opacity-60"
                >
                  {isResettingPaths ? "Cargando rutas…" : "Cargar rutas gestionadas"}
                </button>
              ) : null}
            </div>
          ) : null}

          <div className="mt-6 flex flex-wrap gap-3">
            <button
              type="button"
              onClick={() => void handleSave()}
              disabled={isSaving || isResettingPaths || !isDirty || Boolean(retentionError)}
              className="focus-ring w-full rounded-2xl bg-scs-blue px-5 py-3 text-sm font-semibold text-white shadow-xs disabled:cursor-not-allowed disabled:opacity-60 sm:w-auto"
            >
              {isSaving ? "Guardando…" : "Guardar configuración"}
            </button>
            <button
              type="button"
              onClick={handleReset}
              disabled={isSaving || isResettingPaths || !isDirty}
              className="focus-ring w-full rounded-2xl border border-slate-300 bg-white px-5 py-3 text-sm font-semibold text-slate-700 disabled:cursor-not-allowed disabled:opacity-60 sm:w-auto"
            >
              Descartar cambios
            </button>
          </div>
        </div>
      </section>

      <DataManagementSection />
    </section>
  );
};
