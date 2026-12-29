import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defaultContacts } from "../../shared/fixtures/defaultContacts";
import { ToastProvider } from "../components/feedback/ToastRegion";
import { SettingsPage } from "./SettingsPage";
import { useAppStore, resetBootstrapInFlight } from "../store/useAppStore";
import { useDirectoryUpdateStatus } from "../store/useDirectoryUpdateStatus";
import { editableAppSettingsSchema } from "../../shared/schemas/contact";
import * as updateApi from "../services/directory-update-api";

vi.mock("../services/directory-update-api", () => ({ clearSkippedDirectoryUpdate: vi.fn().mockResolvedValue(undefined) }));

const resetStore = () => {
  resetBootstrapInFlight();
  useAppStore.setState({
    contacts: null,
    settings: null,
    recovery: null,
    selectedRecordId: null,
    query: "",
    selectedType: "all",
    selectedArea: "all",
    selectedTags: [],
    showInactive: false,
    isLoading: true,
    bootstrapStatus: "idle",
    bootstrapError: "",
    bootstrapHelp: ""
  });
};

const editableSettings = {
  editorName: "Samuel",
  dataFilePath: "/tmp/data/contacts.json",
  backupDirectoryPath: "/tmp/backups",
  ui: {
    showInactiveByDefault: false,
    autoBackup: {
      enabled: false,
      trigger: "launch",
      intervalHours: 2,
      editCountThreshold: 10,
      retentionCount: 5
    }
  }
};

const renderPage = () =>
  render(
    <ToastProvider>
      <MemoryRouter>
        <SettingsPage />
      </MemoryRouter>
    </ToastProvider>
  );

describe("SettingsPage automatic backup notice", () => {
  beforeEach(() => {
    resetStore();
    useAppStore.setState({ contacts: defaultContacts, settings: editableSettings as never, isLoading: false, bootstrapStatus: "success" });
    Object.defineProperty(window, "hospitalDirectory", {
      configurable: true,
      value: {
        getBootstrapData: vi.fn(),
        getSettingsDefaults: vi.fn().mockResolvedValue(editableSettings),
        createBackup: vi.fn().mockResolvedValue(undefined),
        listBackups: vi.fn().mockResolvedValue([])
      }
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({ autoBackupFailure: null });
  });

  it("shows the failure as the first thing on the page, ahead of the settings", async () => {
    useAppStore.setState({ autoBackupFailure: { message: "No hay espacio suficiente en el disco.", failedAt: "2026-12-01T10:00:00.000Z" } });

    renderPage();

    const alert = await screen.findByRole("region", { name: "La copia de seguridad automática ha fallado" });
    const firstSection = screen.getByRole("heading", { name: "Configuración básica" });
    expect(alert.compareDocumentPosition(firstSection) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("shows no notice when no backup has failed", () => {
    renderPage();

    expect(screen.queryByText("La copia de seguridad automática ha fallado")).not.toBeInTheDocument();
  });
});

describe("SettingsPage", () => {
  beforeEach(() => {
    resetStore();
    useDirectoryUpdateStatus.setState({ lastCheck: null, checkNow: () => {} });
    Object.defineProperty(window, "hospitalDirectory", {
      configurable: true,
      value: {
        getBootstrapData: vi.fn().mockResolvedValue({
          contacts: defaultContacts,
          settings: editableSettings
        }),
        getSettingsDefaults: vi.fn().mockResolvedValue({
          editorName: "",
          dataFilePath: "/tmp/default-data/contacts.json",
          backupDirectoryPath: "/tmp/default-backups",
          ui: {
            showInactiveByDefault: false,
            autoBackup: editableSettings.ui.autoBackup
          }
        }),
        saveSettings: vi.fn().mockResolvedValue({
          editorName: "Guardia tarde",
          dataFilePath: "/tmp/data/contacts.json",
          backupDirectoryPath: "/tmp/backups",
          ui: {
            showInactiveByDefault: true,
            autoBackup: editableSettings.ui.autoBackup
          }
        }),
        createBackup: vi.fn(),
        createRecord: vi.fn(),
        updateRecord: vi.fn(),
        // DataManagementSection (formerly the standalone Importar/Exportar
        // page) now renders inside SettingsPage and calls listBackups() on mount.
        listBackups: vi.fn().mockResolvedValue([]),
        exportDataset: vi.fn(),
        importDataset: vi.fn(),
        previewCsvImport: vi.fn(),
        resolveCsvImportCounts: vi.fn(),
        importCsvDataset: vi.fn(),
        browseForPath: vi.fn().mockResolvedValue(null)
      }
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("loads editable settings and keeps save disabled until there are changes", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    expect(screen.getByLabelText("Nombre del editor")).toHaveValue("Samuel");
    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/data/contacts.json");
    expect(screen.getByLabelText("Ruta de la carpeta de copias de seguridad")).toHaveValue("/tmp/backups");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
  });

  it("saves the editor name preference (no inactive-default toggle in the UI)", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: /Mostrar inactivos al iniciar/ })).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Nombre del editor"), {
      target: { value: "Guardia tarde" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledWith({
        editorName: "Guardia tarde",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          // showInactiveByDefault is inert dead config now — the
          // already-persisted value is preserved rather than user-editable.
          showInactiveByDefault: false,
          autoBackup: editableSettings.ui.autoBackup
        }
      });
    });

    expect(await screen.findByText(/Configuración guardada/)).toBeInTheDocument();
    expect(screen.getByLabelText("Nombre del editor")).toHaveValue("Guardia tarde");
  });

  it("saves a newly entered update source", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Archivo de actualizaciones del directorio"), {
      target: { value: "  /srv/published/directory.json " }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ updateSourcePath: "/srv/published/directory.json" })
      );
    });
  });

  it("sends an explicit empty update source when the field is cleared", async () => {
    vi.mocked(window.hospitalDirectory.getBootstrapData).mockResolvedValue({
      contacts: defaultContacts,
      settings: { ...editableSettings, updateSourcePath: "/srv/published/directory.json" }
    });
    renderPage();

    expect(await screen.findByLabelText("Archivo de actualizaciones del directorio"))
      .toHaveValue("/srv/published/directory.json");
    fireEvent.change(screen.getByLabelText("Archivo de actualizaciones del directorio"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.saveSettings).toHaveBeenCalled();
    });
    const saved = vi.mocked(window.hospitalDirectory.saveSettings).mock.calls[0][0];
    expect(saved.updateSourcePath).toBe("");
  });

  it("omits the update source from the payload when it did not change, and the payload still parses", async () => {
    renderPage();
    fireEvent.change(await screen.findByLabelText("Nombre del editor"), { target: { value: "Otro" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    await waitFor(() => expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledTimes(1));

    const payload = vi.mocked(window.hospitalDirectory.saveSettings).mock.calls[0][0];
    expect("updateSourcePath" in payload).toBe(false);
    expect(editableAppSettingsSchema.safeParse(payload).success).toBe(true);
  });

  it("clearing a saved update source sends an empty string that the editable schema accepts", async () => {
    vi.mocked(window.hospitalDirectory.getBootstrapData).mockResolvedValue({
      contacts: defaultContacts,
      settings: { ...editableSettings, updateSourcePath: "/srv/published/directory.json" }
    });
    renderPage();
    fireEvent.change(await screen.findByLabelText("Archivo de actualizaciones del directorio"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    await waitFor(() => expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledTimes(1));

    const payload = vi.mocked(window.hospitalDirectory.saveSettings).mock.calls[0][0];
    expect(payload.updateSourcePath).toBe("");
    expect(editableAppSettingsSchema.safeParse(payload).success).toBe(true);
  });

  it("opens the collapsed Avanzado section and focuses the field when the source is invalid", async () => {
    renderPage();
    const input = await screen.findByLabelText("Archivo de actualizaciones del directorio");
    const details = input.closest("details") as HTMLDetailsElement;
    expect(details.open).toBe(false);

    fireEvent.change(input, { target: { value: "directory.json" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => expect(details.open).toBe(true));
    expect(input).toHaveFocus();
  });

  it("keeps a backend rejection when the field is blurred and clears it when the user edits", async () => {
    vi.mocked(window.hospitalDirectory.saveSettings).mockRejectedValue(
      "update source path cannot be inside the backup directory"
    );
    renderPage();
    const input = await screen.findByLabelText("Archivo de actualizaciones del directorio");
    fireEvent.change(input, { target: { value: "/tmp/backups/directory.json" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    await screen.findByText("El archivo no puede estar dentro de la carpeta de copias de seguridad.");

    fireEvent.blur(input);
    expect(screen.getByText("El archivo no puede estar dentro de la carpeta de copias de seguridad.")).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "/srv/directory.json" } });
    expect(screen.queryByText("El archivo no puede estar dentro de la carpeta de copias de seguridad.")).not.toBeInTheDocument();
  });

  it("offers to review a skipped version again, which clears the skip and checks now", async () => {
    const checkNow = vi.fn();
    useDirectoryUpdateStatus.setState({
      checkNow,
      lastCheck: { at: Date.now(), result: { status: "skipped", release: "r1" } }
    });
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Revisar ahora" }));
    await waitFor(() => expect(checkNow).toHaveBeenCalledTimes(1));
    expect(updateApi.clearSkippedDirectoryUpdate).toHaveBeenCalledTimes(1);
  });

  it("rejects a relative update source inline and does not save", async () => {
    renderPage();
    const input = await screen.findByLabelText("Archivo de actualizaciones del directorio");
    fireEvent.change(input, { target: { value: "directory.json" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Indica una ruta absoluta.");
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(input.getAttribute("aria-describedby")).toBe("settings-update-source-path-hint settings-update-source-path-error");
    expect(window.hospitalDirectory.saveSettings).not.toHaveBeenCalled();
  });

  it("validates the update source when the field loses focus and accepts an uppercase extension", async () => {
    renderPage();
    const input = await screen.findByLabelText("Archivo de actualizaciones del directorio");
    fireEvent.change(input, { target: { value: "/srv/published/directory.txt" } });
    fireEvent.blur(input);
    expect(await screen.findByText("El archivo debe terminar en .json.")).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "/srv/published/DIRECTORY.JSON" } });
    fireEvent.blur(input);
    expect(screen.queryByText("El archivo debe terminar en .json.")).not.toBeInTheDocument();
    expect(input).toHaveAttribute("aria-invalid", "false");
  });

  it("shows the backend rejection of an update source inside the backup folder as Spanish inline text", async () => {
    vi.mocked(window.hospitalDirectory.saveSettings).mockRejectedValue(
      "update source path cannot be inside the backup directory"
    );
    renderPage();
    const input = await screen.findByLabelText("Archivo de actualizaciones del directorio");
    fireEvent.change(input, { target: { value: "/tmp/backups/directory.json" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByText("El archivo no puede estar dentro de la carpeta de copias de seguridad."))
      .toHaveAttribute("id", "settings-update-source-path-error");
    expect(screen.queryByText("No se pudo guardar la configuración")).not.toBeInTheDocument();
  });

  it("runs an update check after saving a changed update source but not after other changes", async () => {
    const checkNow = vi.fn();
    useDirectoryUpdateStatus.setState({ checkNow });
    renderPage();
    fireEvent.change(await screen.findByLabelText("Nombre del editor"), { target: { value: "Otro" } });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    await waitFor(() => expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledTimes(1));
    expect(checkNow).not.toHaveBeenCalled();

    fireEvent.change(await screen.findByLabelText("Archivo de actualizaciones del directorio"), {
      target: { value: "/srv/published/directory.json" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    await waitFor(() => expect(checkNow).toHaveBeenCalledTimes(1));
  });

  it("shows the last update check as a status line", async () => {
    useDirectoryUpdateStatus.setState({
      lastCheck: { at: new Date(2026, 0, 5, 9, 7).getTime(), result: { status: "up-to-date", release: "r1" } }
    });
    renderPage();
    const line = await screen.findByText(/Última comprobación/);
    expect(line).toHaveTextContent("Última comprobación 09:07: el directorio está al día.");
    expect(line).toHaveAttribute("role", "status");
  });

  it("names the update source browse button with its visible text and locks every picker while one is open", async () => {
    let pick: (value: string | null) => void = () => {};
    vi.mocked(window.hospitalDirectory.browseForPath).mockReturnValue(new Promise((resolve) => { pick = resolve; }));
    renderPage();
    const browse = await screen.findByRole("button", { name: "Examinar archivo de actualizaciones" });
    expect(browse).toHaveAccessibleName("Examinar archivo de actualizaciones");

    fireEvent.click(browse);
    expect(await screen.findByRole("button", { name: "Examinando…" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" })).toBeDisabled();

    pick("/srv/published/directory.json");
    await waitFor(() => expect(screen.getByLabelText("Archivo de actualizaciones del directorio")).toHaveValue("/srv/published/directory.json"));
    expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).toBeEnabled();
  });

  it("does not put literal backticks in the update source hint", async () => {
    renderPage();
    await screen.findByLabelText("Archivo de actualizaciones del directorio");
    expect(document.getElementById("settings-update-source-path-hint")?.textContent).not.toContain("`");
  });

  it("restores the last persisted values when discarding changes", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Nombre del editor"), {
      target: { value: "Temporal" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Descartar cambios" }));

    expect(screen.getByLabelText("Nombre del editor")).toHaveValue("Samuel");
    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/data/contacts.json");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
  });

  it("requires a valid retention value before saving automatic backup settings", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("checkbox", { name: "Activar copia de seguridad automática" }));
    fireEvent.change(screen.getByLabelText("Cuándo crear la copia de seguridad automática"), {
      target: { value: "intervalHours" }
    });
    fireEvent.change(screen.getByLabelText("Horas entre copias de seguridad automáticas"), {
      target: { value: "1.5" }
    });
    fireEvent.change(screen.getByLabelText("Copias de seguridad que se conservan"), {
      target: { value: "1.5" }
    });
    expect(screen.getByLabelText("Copias de seguridad que se conservan")).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("alert")).toHaveTextContent("Indica un número entero entre 1 y 5.");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    expect(window.hospitalDirectory.saveSettings).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("Copias de seguridad que se conservan"), {
      target: { value: "999" }
    });
    expect(screen.getByLabelText("Copias de seguridad que se conservan")).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("alert")).toHaveTextContent("Indica un número entero entre 1 y 5.");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    expect(window.hospitalDirectory.saveSettings).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("Copias de seguridad que se conservan"), {
      target: { value: "5" }
    });
    fireEvent.change(screen.getByLabelText("Cuándo crear la copia de seguridad automática"), {
      target: { value: "launch" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledWith({
        editorName: "Samuel",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false,
          autoBackup: {
            enabled: true,
            trigger: "launch",
            intervalHours: 1,
            editCountThreshold: 10,
            retentionCount: 5
          }
        }
      });
    });
  });

  it("requires then saves the retention limit when automatic backups are disabled", async () => {
    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    const retentionInput = screen.getByLabelText("Copias de seguridad que se conservan");
    expect(retentionInput).toBeEnabled();
    expect(screen.getByText("De 1 a 5 copias por tipo: contactos, buscas, configuración y automáticas.")).toBeInTheDocument();

    fireEvent.change(retentionInput, { target: { value: "0" } });
    expect(retentionInput).toHaveAttribute("aria-invalid", "true");
    expect(retentionInput).toHaveAttribute("aria-describedby", "settings-autobackup-retention-hint settings-autobackup-retention-error");
    expect(screen.getByRole("alert")).toHaveTextContent("Indica un número entero entre 1 y 5.");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    expect(window.hospitalDirectory.saveSettings).not.toHaveBeenCalled();

    fireEvent.change(retentionInput, { target: { value: "4" } });
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledWith({
        editorName: "Samuel",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false,
          autoBackup: {
            enabled: false,
            trigger: "launch",
            intervalHours: 2,
            editCountThreshold: 10,
            retentionCount: 4
          }
        }
      });
    });
  });

  it("exposes a busy status while settings are still loading", () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockImplementation(
      () => new Promise(() => undefined)
    );

    renderPage();

    const loadingState = screen.getByRole("status");
    expect(loadingState).toHaveAttribute("aria-busy", "true");
    expect(loadingState).toHaveTextContent("Cargando configuración");
  });

  it("calls ensureBootstrapLoaded on mount and shows settings after load (direct route entry)", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: editableSettings
    });

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).toHaveBeenCalledTimes(1);
  });

  it("does not reload bootstrap when store already has settings (route transition)", async () => {
    useAppStore.setState({
      contacts: defaultContacts,
      settings: editableSettings,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).not.toHaveBeenCalled();
  });

  it("shows a save error without mutating the store", async () => {
    window.hospitalDirectory.saveSettings = vi.fn().mockRejectedValue(new Error("write failed"));

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Nombre del editor"), {
      target: { value: "Fallo" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByText("No se pudo guardar la configuración")).toBeInTheDocument();
    expect(await screen.findByText("write failed")).toBeInTheDocument();
    expect(screen.getAllByRole("alert").filter((alert) => alert.textContent?.includes("write failed"))).toHaveLength(1);
    expect(useAppStore.getState().settings).toEqual(editableSettings);
  });

  it("loads managed paths into the form after a path validation failure", async () => {
    window.hospitalDirectory.saveSettings = vi
      .fn()
      .mockRejectedValueOnce(new Error("Ruta inválida"));

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Ruta del archivo de datos"), {
      target: { value: "/tmp/data/existente.json" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    expect((await screen.findAllByText("Ruta inválida")).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "Cargar rutas gestionadas" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.getSettingsDefaults).toHaveBeenCalledTimes(1);
    });

    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/default-data/contacts.json");
    expect(screen.getByLabelText("Ruta de la carpeta de copias de seguridad")).toHaveValue("/tmp/default-backups");
    expect(window.hospitalDirectory.saveSettings).toHaveBeenCalledTimes(1);
    expect(useAppStore.getState().settings).toEqual(editableSettings);
  });

  it("does not offer managed path reset for non-path save errors", async () => {
    window.hospitalDirectory.saveSettings = vi.fn().mockRejectedValue(new Error("write failed"));

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Nombre del editor"), {
      target: { value: "Fallo" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByText("No se pudo guardar la configuración")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cargar rutas gestionadas" })).not.toBeInTheDocument();
  });

  it("offers managed path reset when the page mounts with existing settings", async () => {
    useAppStore.setState({
      contacts: defaultContacts,
      settings: editableSettings,
      recovery: null,
      selectedRecordId: null,
      query: "",
      selectedType: "all",
      selectedArea: "all",
      selectedTags: [],
      showInactive: false,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });
    window.hospitalDirectory.saveSettings = vi.fn().mockRejectedValue(new Error("Ruta inválida"));

    renderPage();

    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Ruta del archivo de datos"), {
      target: { value: "/tmp/data/existente.json" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByText("No se pudo guardar la configuración")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cargar rutas gestionadas" })).toBeInTheDocument();
  });

  it("Browse data file: successful pick populates the input and marks form dirty", async () => {
    window.hospitalDirectory.browseForPath = vi.fn().mockResolvedValue("/new/path/contacts.json");

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar archivo de datos" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/new/path/contacts.json");
    });
    expect(window.hospitalDirectory.browseForPath).toHaveBeenCalledWith("dataFile");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).not.toBeDisabled();
  });

  it("Browse data file: cancelled pick (null) leaves the input unchanged", async () => {
    window.hospitalDirectory.browseForPath = vi.fn().mockResolvedValue(null);

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar archivo de datos" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.browseForPath).toHaveBeenCalled();
    });
    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/data/contacts.json");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
  });

  it("Browse backup dir: successful pick populates the input and marks form dirty", async () => {
    window.hospitalDirectory.browseForPath = vi.fn().mockResolvedValue("/new/backups");

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Ruta de la carpeta de copias de seguridad")).toHaveValue("/new/backups");
    });
    expect(window.hospitalDirectory.browseForPath).toHaveBeenCalledWith("backupDirectory");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).not.toBeDisabled();
  });

  it("Browse backup dir: cancelled pick (null) leaves the input unchanged", async () => {
    window.hospitalDirectory.browseForPath = vi.fn().mockResolvedValue(null);

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.browseForPath).toHaveBeenCalled();
    });
    expect(screen.getByLabelText("Ruta de la carpeta de copias de seguridad")).toHaveValue("/tmp/backups");
    expect(screen.getByRole("button", { name: "Guardar configuración" })).toBeDisabled();
  });

  it("Browse buttons are disabled while save is in progress", async () => {
    window.hospitalDirectory.saveSettings = vi.fn().mockImplementation(
      () => new Promise(() => undefined)
    );

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Nombre del editor"), {
      target: { value: "Trigger dirty" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" })).toBeDisabled();
    });
  });

  it.each([
    ["El archivo no es un JSON válido. Elige otro archivo.", "No se pudo guardar la configuración. El archivo no es un JSON válido. Elige otro archivo."],
    ["No se pudo acceder a los datos de la aplicación. No se ha cambiado nada. Inténtalo de nuevo.", "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada. Inténtalo de nuevo."],
    ["invalid data in settings.json: file is too large", "No se pudo guardar la configuración."]
  ])("shows the reason of a string rejection from saveSettings only when it is a known Spanish one: %s", async (rejection, shown) => {
    window.hospitalDirectory.saveSettings = vi.fn().mockRejectedValueOnce(rejection);

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Ruta del archivo de datos"), {
      target: { value: "/tmp/data/existente.json" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));

    expect(await screen.findByText(shown)).toBeInTheDocument();
    expect(screen.queryByText("invalid data in settings.json: file is too large")).not.toBeInTheDocument();
  });

  it("Browse buttons are re-enabled after path reset returns", async () => {
    // Produce a path-related save error so "Cargar rutas gestionadas" becomes available.
    window.hospitalDirectory.saveSettings = vi.fn().mockRejectedValueOnce(
      new Error("Ruta inválida")
    );

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Ruta del archivo de datos"), {
      target: { value: "/tmp/data/existente.json" }
    });
    fireEvent.click(screen.getByRole("button", { name: "Guardar configuración" }));
    const resetBtn = await screen.findByRole("button", { name: "Cargar rutas gestionadas" });
    expect(resetBtn).toBeInTheDocument();

    // At this point the managed reset action is already available, so this test exercises
    // the branch where managed defaults have been loaded. Even if getSettingsDefaults is
    // mocked to never resolve here, clicking reset must not leave either Browse button
    // stuck in a disabled state once the handler returns.
    window.hospitalDirectory.getSettingsDefaults = vi.fn().mockReturnValue(
      new Promise(() => {})
    );
    fireEvent.click(resetBtn);

    // Both Browse buttons must be enabled after reset.
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).not.toBeDisabled();
      expect(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" })).not.toBeDisabled();
    });
  });

  it("Browse data file in-flight: the other Browse button is disabled until resolved", async () => {
    let resolve!: (v: string | null) => void;
    window.hospitalDirectory.browseForPath = vi.fn().mockReturnValue(
      new Promise<string | null>((res) => { resolve = res; })
    );

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar archivo de datos" }));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" })).toBeDisabled();
    });

    resolve(null);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Seleccionar carpeta de copias de seguridad" })).not.toBeDisabled();
      expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).not.toBeDisabled();
    });
  });

  it("Browse data file button announces a busy accessible name while the picker is open", async () => {
    let resolve!: (v: string | null) => void;
    window.hospitalDirectory.browseForPath = vi.fn().mockReturnValue(
      new Promise<string | null>((res) => { resolve = res; })
    );

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    const browseButton = screen.getByRole("button", { name: "Seleccionar archivo de datos" });
    fireEvent.click(browseButton);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Examinando archivos…" })).toHaveAttribute("aria-busy", "true");
    });
    expect(screen.getByRole("button", { name: "Examinando archivos…" })).toHaveTextContent("Examinando…");

    resolve(null);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Seleccionar archivo de datos" })).toHaveAttribute("aria-busy", "false");
    });
  });

  it("Browse rejection shows an error toast without mutating the path field", async () => {
    window.hospitalDirectory.browseForPath = vi.fn().mockRejectedValue(new Error("dialog failed"));

    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Seleccionar archivo de datos" }));

    expect((await screen.findAllByText(/dialog failed/)).length).toBeGreaterThan(0);
    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/data/contacts.json");
  });

  // The "Estado actual" sidebar and "Qué cambia al guardar" explainer
  // panel were removed as noise for a non-technical operator — everything they
  // showed either duplicated the editable fields already on the page or the
  // header watermark. See the "Avanzado" disclosure tests below for the
  // coverage that replaced the old path-field assertions.

  it("path fields are folded away behind a collapsed 'Avanzado' disclosure by default", async () => {
    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    const disclosureToggle = screen.getByText("Avanzado");
    const details = disclosureToggle.closest("details");
    expect(details).not.toBeNull();
    expect(details).not.toHaveAttribute("open");

    fireEvent.click(disclosureToggle);
    expect(details).toHaveAttribute("open");
    expect(screen.getByLabelText("Ruta del archivo de datos")).toHaveValue("/tmp/data/contacts.json");
    expect(screen.getByLabelText("Ruta de la carpeta de copias de seguridad")).toHaveValue("/tmp/backups");
  });

  it("removed noise (Estado actual sidebar, Qué cambia al guardar explainer) is gone", async () => {
    renderPage();
    expect(await screen.findByText("Configuración básica")).toBeInTheDocument();

    expect(screen.queryByText("Estado actual")).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Qué cambia al guardar" })).not.toBeInTheDocument();
  });

  it("does not expose duplicate search in settings", async () => {
    renderPage();

    expect(await screen.findByRole("heading", { name: "Configuración" })).toBeInTheDocument();
    expect(screen.queryByText("Buscar duplicados")).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Buscar duplicados" })).not.toBeInTheDocument();
  });
});
