import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defaultContacts } from "../../../shared/fixtures/defaultContacts";
import { ToastProvider } from "../feedback/ToastRegion";
import { DataManagementSection } from "./DataManagementSection";
import { useAppStore, resetBootstrapInFlight } from "../../store/useAppStore";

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
        <DataManagementSection />
      </MemoryRouter>
    </ToastProvider>
  );

// The native picker opens directly from the single Importar button.
const openImportPicker = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Importar" }));
};

// Conflict policy radios by their label. A role query computes the accessible name of every
// radio on the page, which dominated the 5000-conflict tests; the label text is the same name.
const policyRadios = (label: string) =>
  Array.from(document.querySelectorAll<HTMLInputElement>('input[type="radio"]')).filter(
    (radio) => radio.labels?.[0]?.textContent?.trim() === label
  );

const openAdvancedRecovery = () => {
  fireEvent.click(screen.getByText("Recuperación avanzada"));
};

const defaultCsvPreview = {
  importToken: "csv-token-1",
  fileName: "directory.csv",
  detectedFormat: "exportación cruda de hoja de servicios",
  detectionConfidence: "medium",
  totalRowCount: 2,
  validRowCount: 2,
  invalidRowCount: 0,
  warningCount: 1,
  recordCount: 2,
  mergedRecordCount: defaultContacts.records.length + 1,
  createdCount: 1,
  updatedCount: 1,
  typeCounts: {
    person: 1,
    service: 1
  },
  areaCounts: {
    otros: 1
  },
  rowIssues: [],
  warnings: [
    {
      rowNumber: 3,
      displayName: "Urgencias",
      message: "El área \"urgencias\" no está soportada y se omitirá."
    }
  ],
  previewRows: [
    {
      rowNumber: 2,
      status: "accepted",
      displayName: "Admisión General",
      type: "service",
      department: "Admisión",
      area: "gestion-administracion",
      phone1Number: "12345"
    },
    {
      rowNumber: 3,
      status: "warning",
      displayName: "Urgencias",
      type: "service",
      department: "Urgencias",
      phone1Number: "99999",
      warningMessages: ["El área \"urgencias\" no está soportada y se omitirá."]
    }
  ]
};

// OIR-276: backupPath/importedFilePath are absolute filesystem paths that
// AppDataService keeps main-process-only — the IPC boundary strips them
// before this shape ever reaches the renderer, so the renderer-facing mock
// fixture below intentionally omits both fields.
const defaultJsonImportResult = {
  contacts: {
    ...defaultContacts,
    records: [
      {
        ...defaultContacts.records[0]!,
        id: "cnt_replaced",
        displayName: "Directorio importado"
      }
    ]
  },
  settings: editableSettings,
  recordCount: 1
};

describe("DataManagementSection (Configuración data section)", () => {
  beforeEach(() => {
    resetStore();
    Object.defineProperty(window, "hospitalDirectory", {
      configurable: true,
      value: {
        getBootstrapData: vi.fn().mockResolvedValue({
          contacts: defaultContacts,
          settings: editableSettings
        }),
        saveSettings: vi.fn(),
        // OIR-276: createBackup() resolves to void — the absolute backup
        // path never crosses the IPC boundary into the renderer.
        createBackup: vi.fn().mockResolvedValue(undefined),
        createRecord: vi.fn(),
        updateRecord: vi.fn(),
        // OIR-276: listBackups() entries omit the absolute filePath.
        listBackups: vi.fn().mockResolvedValue([
          {
            fileName: "contacts-1.json",
            createdAt: "2026-04-19T18:00:00.000Z",
            sizeBytes: 2048
          }
        ]),
        // OIR-276: restoreBackup()/importCsvDataset()/exportDataset() below
        // omit backupPath/importedFilePath/filePath — those absolute paths
        // stay main-process-only.
        restoreBackup: vi.fn().mockResolvedValue({
          contacts: {
            ...defaultContacts,
            records: [
              {
                ...defaultContacts.records[0]!,
                id: "cnt_restored",
                displayName: "Directorio restaurado"
              }
            ]
          },
          settings: editableSettings,
          recordCount: 1
        }),
        exportDataset: vi.fn().mockResolvedValue({
          fileName: "share.json",
          exportedAt: defaultContacts.exportedAt,
          recordCount: defaultContacts.records.length,
          beeperRecordCount: 0,
          importedBeeperRecordCount: 0
        }),
        recoverAuditLog: vi.fn().mockResolvedValue(undefined),
        // The component only calls pickAndImportDataset() — default to
        // the CSV-preview flow since most tests exercise it. Tests that need the
        // JSON flows override this per-test with their schema-specific kind.
        pickAndImportDataset: vi.fn().mockResolvedValue({
          kind: "csv-preview",
          preview: { ...defaultCsvPreview }
        }),
        confirmJsonImport: vi.fn(),
        cancelJsonImport: vi.fn().mockResolvedValue(undefined),
        cancelCsvImportPreview: vi.fn().mockResolvedValue(undefined),
        resolveCsvImportCounts: vi.fn().mockResolvedValue({
          createdCount: 0,
          updatedCount: 0,
          unchangedCount: 0,
          mergedRecordCount: 0
        }),
        importCsvDataset: vi.fn().mockResolvedValue({
          contacts: {
            ...defaultContacts,
            records: [
              {
                ...defaultContacts.records[0]!,
                id: "cnt_csv_imported",
                displayName: "Directorio CSV"
              }
            ]
          },
          settings: editableSettings,
          recordCount: defaultContacts.records.length + 1,
          warningCount: 1,
          invalidRowCount: 0,
          createdCount: 1,
          updatedCount: 1,
          beeperImportStatus: { status: "not-applicable", parsedCellCount: 0 }
        })
      }
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("loads backup inventory and the total current dataset summary", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    // The fetched backup inventory now only drives the single
    // "Última copia de seguridad" date indicator — no per-backup list.
    expect(await screen.findByText(/Última copia de seguridad:/)).toBeInTheDocument();
    expect(screen.getByText("Registros totales en memoria").nextElementSibling).toHaveTextContent(String(defaultContacts.records.length));
    expect(screen.getByText("Última actualización del directorio")).toBeInTheDocument();
  });

  it("clears a pending automatic backup failure once a manual backup succeeds", async () => {
    useAppStore.setState({ autoBackupFailure: { message: "Sin espacio.", failedAt: "2026-12-01T10:00:00.000Z" } });
    renderPage();
    await screen.findByText("Datos e importación");

    fireEvent.click(screen.getByRole("button", { name: "Crear copia de seguridad" }));

    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
  });

  it("distinguishes local contact backups from the portable combined export", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(screen.getByText("Crea una copia local solo de los contactos.")).toBeInTheDocument();
    expect(screen.getByText("Exporta contactos y buscas en un único archivo portable.")).toBeInTheDocument();
  });

  it("keeps recovery guidance and audit reset in an advanced native disclosure", async () => {
    renderPage();

    const disclosureToggle = await screen.findByText("Recuperación avanzada");
    const details = disclosureToggle.closest("details");

    expect(details).not.toBeNull();
    expect(details).not.toHaveAttribute("open");
    expect(disclosureToggle.tagName).toBe("SUMMARY");
    disclosureToggle.focus();
    expect(disclosureToggle).toHaveFocus();
    expect(screen.getByRole("button", { name: "Restablecer registro de auditoría" }).closest("details")).not.toHaveAttribute("open");

    fireEvent.click(disclosureToggle);

    expect(details).toHaveAttribute("open");
    expect(screen.getByRole("button", { name: "Restablecer registro de auditoría" })).toBeInTheDocument();
    expect(screen.getByText(/Ábrela desde el botón «Importar» de arriba/)).toBeInTheDocument();
  });

  it("explains the supported imported data and formats", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(
      screen.getByText("Importa agenda, buscas o configuración. Los datos que se sobrescriban se respaldan antes.")
    ).toBeInTheDocument();
    // pickAndImportDataset's native dialog filter also accepts .json
    // (it doubles as the backup-restore entry point) — the visible format
    // list must say so, otherwise the restore path looks unsupported.
    expect(screen.getByText("Formatos admitidos: JSON, CSV, ODS, XLS, XLSX")).toBeInTheDocument();
  });

  it("removes the 'Guardar la copia en otra carpeta' secondary link from the backup card", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Guardar la copia en otra carpeta/ })).not.toBeInTheDocument();
  });

  it("creates a backup and shows success feedback", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Crear copia de seguridad/ }));

    await waitFor(() => {
      expect(window.hospitalDirectory.createBackup).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByText("Copia de seguridad creada.")).toBeInTheDocument();
  });

  it("requires confirmation before replacing the damaged audit log", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    openAdvancedRecovery();
    fireEvent.click(screen.getByRole("button", { name: "Restablecer registro de auditoría" }));

    const dialog = await screen.findByRole("dialog", { name: "Restablecer registro de auditoría" });
    expect(dialog).toHaveTextContent("Las copias en cuarentena se conservarán.");
    expect(dialog).not.toHaveTextContent("/tmp");
    expect(window.hospitalDirectory.recoverAuditLog).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    expect(window.hospitalDirectory.recoverAuditLog).not.toHaveBeenCalled();
  });

  it("replaces the active audit log after confirmation", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    openAdvancedRecovery();
    fireEvent.click(screen.getByRole("button", { name: "Restablecer registro de auditoría" }));
    fireEvent.click(await screen.findByRole("button", { name: "Restablecer registro" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.recoverAuditLog).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByText("Registro de auditoría restablecido.")).toBeInTheDocument();
  });

  it("keeps focus on the audit recovery status while the confirmation is applying", async () => {
    let resolveRecovery!: () => void;
    window.hospitalDirectory.recoverAuditLog = vi.fn().mockReturnValue(new Promise<void>((resolve) => { resolveRecovery = resolve; }));
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    openAdvancedRecovery();
    fireEvent.click(screen.getByRole("button", { name: "Restablecer registro de auditoría" }));
    fireEvent.click(await screen.findByRole("button", { name: "Restablecer registro" }));

    const status = await screen.findByText("Restableciendo el registro de auditoría…");
    expect(status).toHaveFocus();
    resolveRecovery();
  });

  it("does not show filesystem paths when audit-log recovery fails", async () => {
    window.hospitalDirectory.recoverAuditLog = vi.fn().mockRejectedValue(
      new Error("EACCES: /Users/operator/Library/Application Support/HospiAgenda/data/audit-log.json")
    );
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    openAdvancedRecovery();
    fireEvent.click(screen.getByRole("button", { name: "Restablecer registro de auditoría" }));
    fireEvent.click(await screen.findByRole("button", { name: "Restablecer registro" }));

    expect(await screen.findByText("No se pudo restablecer el registro de auditoría.")).toBeInTheDocument();
    expect(screen.queryByText(/\/Users\/operator/)).not.toBeInTheDocument();
  });

  it("shows the backup service error message when manual backup fails", async () => {
    window.hospitalDirectory.createBackup = vi
      .fn()
      .mockRejectedValue(new Error("No se pudo crear la copia de seguridad del directorio. Ruta afectada: /tmp/backups."));

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Crear copia de seguridad/ }));

    expect(
      await screen.findByText("No se pudo crear la copia de seguridad del directorio.")
    ).toBeInTheDocument();
  });

  it("opens the native picker directly", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Importar" }));

    await waitFor(() => {
      expect(window.hospitalDirectory.pickAndImportDataset).toHaveBeenCalledTimes(1);
    });
  });

  it("imports a JSON dataset after confirmation and refreshes the store", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "contacts-json", fileName: "contacts.json", detectedType: "contacts", recordCount: 1, currentRecordCount: 2 }
    });
    window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue({ kind: "contacts-import", result: defaultJsonImportResult });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    await waitFor(() => {
      expect(window.hospitalDirectory.pickAndImportDataset).toHaveBeenCalledTimes(1);
    });
    fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));
    await waitFor(() => expect(useAppStore.getState().contacts?.records[0]?.displayName).toBe("Directorio importado"));
    expect(await screen.findByText("Importación completada.")).toBeInTheDocument();
  });

  it("imports a combined JSON dataset and reports both stores", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "combined-json", fileName: "all.json", detectedType: "combined", recordCount: 1, beeperRecordCount: 2, importedBeeperRecordCount: 3, teamCount: 2, currentRecordCount: 2, currentBeeperRecordCount: 4 }
    });
    window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue({ kind: "combined-import", result: { ...defaultJsonImportResult, beeperRecordCount: 2, importedBeeperRecordCount: 3 } });

    renderPage();
    await screen.findByText("Datos e importación");
    await openImportPicker();
    expect(await screen.findByText(/1 contactos y 5 buscas y 2 equipos/)).toBeInTheDocument();
    fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));

    await waitFor(() => expect(useAppStore.getState().contacts?.records[0]?.displayName).toBe("Directorio importado"));
    expect(await screen.findByText("Importación completada.")).toBeInTheDocument();
  });

  it("exports contacts and beepers in one portable file", async () => {
    window.hospitalDirectory.exportDataset = vi.fn().mockResolvedValue({
      fileName: "hospiagenda-data.json",
      exportedAt: defaultContacts.exportedAt,
      recordCount: 2,
      beeperRecordCount: 1,
      importedBeeperRecordCount: 4
    });

    renderPage();
    await screen.findByText("Datos e importación");
    fireEvent.click(screen.getByRole("button", { name: "Exportar archivo portable" }));

    expect(window.hospitalDirectory.exportDataset).toHaveBeenCalledTimes(1);
    expect(await screen.findByText("Archivo exportado: 2 contactos y 5 buscas.")).toBeInTheDocument();
  });

  it("imports a beepers JSON dataset through the unified picker", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "beepers-json", fileName: "beepers.json", detectedType: "beepers", recordCount: 0, importedBeeperRecordCount: 231, teamCount: 0, currentBeeperRecordCount: 4 }
    });
    window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue({ kind: "beepers-import", recordCount: 0, importedRecordCount: 231 });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));

    await waitFor(() => expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(2));
    expect(await screen.findByText("Importación completada.")).toBeInTheDocument();
  });

  it("shows the team count in an iMessage beepers import confirmation", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "imessage-json", fileName: "imessage.json", detectedType: "beepers", recordCount: 0, importedBeeperRecordCount: 231, teamCount: 7, currentBeeperRecordCount: 4 }
    });

    renderPage();
    await screen.findByText("Datos e importación");
    await openImportPicker();

    expect(await screen.findByText(/231 buscas y 7 equipos/)).toBeInTheDocument();
  });

  it("shows zero teams when the iMessage import contains none", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "imessage-no-teams", fileName: "imessage.json", detectedType: "beepers", recordCount: 0, importedBeeperRecordCount: 231, teamCount: 0, currentBeeperRecordCount: 4 }
    });

    renderPage();
    await screen.findByText("Datos e importación");
    await openImportPicker();

    expect(await screen.findByText(/231 buscas y 0 equipos/)).toBeInTheDocument();
  });

  it("imports settings while keeping the current contacts loaded", async () => {
    const importedSettings = {
      ...editableSettings,
      editorName: "Configuración importada",
      ui: {
        ...editableSettings.ui,
        showInactiveByDefault: true
      }
    };
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "settings-json", fileName: "settings.json", detectedType: "settings" }
    });
    window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue({ kind: "settings-import", settings: importedSettings });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));

    await waitFor(() => {
      expect(useAppStore.getState().settings?.editorName).toBe("Configuración importada");
    });
    expect(useAppStore.getState().contacts?.records).toHaveLength(defaultContacts.records.length);
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(2);
    expect(
      await screen.findByText("Importación completada.")
    ).toBeInTheDocument();
  });

  it("dismisses the file dialog without a warning", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({ kind: "cancelled" });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    await waitFor(() => expect(screen.getByRole("button", { name: "Importar" })).toBeEnabled());
    expect(screen.queryByText("Selección cancelada.")).not.toBeInTheDocument();
  });

  it("shows an error toast for an unsupported file extension", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "unsupported-extension",
      extension: "exe"
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(
      await screen.findByText("Tipo de archivo no admitido (.exe). Elige una copia de seguridad o una hoja de cálculo (CSV, ODS, XLS o XLSX).")
    ).toBeInTheDocument();
  });

  it("shows the import error when the picker/dispatch call fails", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi
      .fn()
      .mockRejectedValue(new Error("La cabecera del CSV contiene columnas que no pertenecen a la plantilla oficial: legacyDesk. Corrige el archivo antes de importarlo."));

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(
      await screen.findByText(
        "La cabecera del CSV contiene columnas que no pertenecen a la plantilla oficial: legacyDesk. Corrige el archivo antes de importarlo."
      )
    ).toBeInTheDocument();
    expect(screen.queryByText("Vista previa importación")).not.toBeInTheDocument();
  });

  it("exposes a busy status while bootstrap data is still loading", async () => {
    let resolveBootstrap: ((value: Awaited<ReturnType<typeof window.hospitalDirectory.getBootstrapData>>) => void) | null = null;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveBootstrap = resolve;
        })
    );

    renderPage();

    const loadingState = screen.getByRole("status");
    expect(loadingState).toHaveAttribute("aria-busy", "true");
    expect(loadingState).toHaveTextContent("Cargando importación y copias de seguridad");

    resolveBootstrap?.({
      contacts: defaultContacts,
      settings: editableSettings
    });

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
  });

  it("calls ensureBootstrapLoaded on mount then loads backups (direct route entry)", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).toHaveBeenCalledTimes(1);
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(1);
    expect(await screen.findByText(/Última copia de seguridad:/)).toBeInTheDocument();
  });

  it("does not reload bootstrap when store already has data (route transition), only loads backups", async () => {
    useAppStore.setState({
      contacts: defaultContacts,
      settings: editableSettings,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).not.toHaveBeenCalled();
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(1);
  });

  it("does not hang on the spinner when bootstrap fails — exits loading state and shows error", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockRejectedValue(new Error("IPC failed"));

    renderPage();

    // Should exit the spinner; aria-busy must not remain true indefinitely
    await waitFor(() => {
      const status = screen.getByRole("status");
      expect(status).not.toHaveAttribute("aria-busy", "true");
    });
    // listBackups must NOT be called when bootstrap failed
    expect(window.hospitalDirectory.listBackups).not.toHaveBeenCalled();
  });

  it("appends the backend technical detail to the backup list load error", async () => {
    window.hospitalDirectory.listBackups = vi
      .fn()
      .mockRejectedValue("operación: listar copias de seguridad; tipo de error: permiso denegado; código del sistema: 5");

    renderPage();

    expect(
      await screen.findByText(
        "No se pudo cargar la lista de copias de seguridad. Inténtalo de nuevo. Detalle técnico: operación: listar copias de seguridad; tipo de error: permiso denegado; código del sistema: 5"
      )
    ).toBeInTheDocument();
  });

  it("keeps the plain backup list load error when the backend gives no detail", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockRejectedValue(undefined);

    renderPage();

    expect(
      await screen.findByText("No se pudo cargar la lista de copias de seguridad. Inténtalo de nuevo.")
    ).toBeInTheDocument();
    expect(screen.queryByText(/Detalle técnico/)).not.toBeInTheDocument();
  });

  it("shows a backup refresh error instead of throwing on rejection", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    window.hospitalDirectory.listBackups = vi
      .fn()
      .mockRejectedValue("operación: listar copias de seguridad; tipo de error: no encontrado");

    fireEvent.click(screen.getByRole("button", { name: "Actualizar" }));

    expect(
      await screen.findByText(
        "No se pudo actualizar la lista de copias de seguridad. Inténtalo de nuevo. Detalle técnico: operación: listar copias de seguridad; tipo de error: no encontrado"
      )
    ).toBeInTheDocument();
  });

  it("keeps an unrecognised backend string out of the technical detail", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    window.hospitalDirectory.listBackups = vi.fn().mockRejectedValue("invalid data in contacts.json: file is too large");

    fireEvent.click(screen.getByRole("button", { name: "Actualizar" }));

    expect(
      await screen.findByText("No se pudo actualizar la lista de copias de seguridad. Inténtalo de nuevo.")
    ).toBeInTheDocument();
    expect(screen.queryByText(/contacts\.json|Detalle técnico/)).not.toBeInTheDocument();
  });

  it("renders a fallback label for invalid timestamps in backups", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue([
      {
        fileName: "broken-date.json",
        createdAt: "not-a-date",
        sizeBytes: 1200
      }
    ]);

    renderPage();

    expect(await screen.findByText("Fecha no válida")).toBeInTheDocument();
  });

  it("previews a spreadsheet file and imports it after confirmation", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();
    expect(screen.getByText("directory.csv")).toBeInTheDocument();
    expect(screen.getByText(/Formato detectado: exportación cruda de hoja de servicios/)).toBeInTheDocument();
    // Confidence note is shown in the preview panel (not in the toast)
    expect(screen.getByText(/Confianza media en la detección del formato\. Revisa la vista previa\./)).toBeInTheDocument();
    expect(screen.getByText("El área \"urgencias\" no está soportada y se omitirá.")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    await waitFor(() => {
      expect(window.hospitalDirectory.importCsvDataset).toHaveBeenCalledWith("csv-token-1", []);
    });
    expect(useAppStore.getState().contacts?.records[0]?.displayName).toBe("Directorio CSV");
    expect(await screen.findByText("Importación completada. 1 alta y 1 actualización.")).toBeInTheDocument();
  });

  describe("import steps and backup notice", () => {
    const currentStep = (scope: HTMLElement | Document = document) =>
      Array.from(scope.querySelectorAll('ol[aria-label="Pasos de la importación"] [aria-current="step"]')).map((item) => item.textContent);

    it("starts on the first step", async () => {
      renderPage();

      await screen.findByText("Datos e importación");

      expect(currentStep()).toEqual([expect.stringContaining("Elegir archivo")]);
    });

    it("moves to review when a spreadsheet preview opens and to confirm when the dialog opens", async () => {
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();
      await screen.findByText("Vista previa importación");

      expect(currentStep()).toEqual([expect.stringContaining("Revisar")]);

      fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
      const dialog = await screen.findByRole("dialog");

      expect(currentStep()).toEqual([expect.stringContaining("Confirmar")]);
      expect(within(dialog).queryByRole("list", { name: "Pasos de la importación" })).not.toBeInTheDocument();
    });

    it("keeps a JSON file on the review step, since its one dialog is the review, and states the backup", async () => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
        kind: "json-preview",
        preview: { importToken: "contacts-json", fileName: "contacts.json", detectedType: "contacts", recordCount: 1, currentRecordCount: 2 }
      });
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();

      const dialog = await screen.findByRole("dialog");

      expect(currentStep()).toEqual([expect.stringContaining("Revisar")]);
      expect(within(dialog).queryByRole("list", { name: "Pasos de la importación" })).not.toBeInTheDocument();
      expect(dialog).toHaveTextContent("Se creará una copia de seguridad antes de aplicar los cambios.");
    });

    it("tells where the backup is after a successful import", async () => {
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();
      fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
      fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

      const notice = await screen.findByRole("region", { name: "Copia de seguridad de la importación" });

      expect(notice).toHaveTextContent("Antes de importar se guardó una copia de seguridad");
      expect(notice).toHaveTextContent("backups");
      expect(within(notice).queryByRole("button", { name: "Ver cómo recuperar la copia" })).not.toBeInTheDocument();
      expect(currentStep()).toEqual([expect.stringContaining("Elegir archivo")]);
    });

    it("closes the backup notice with its Cerrar button and returns focus to Importar", async () => {
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();
      fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
      fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);
      const notice = await screen.findByRole("region", { name: "Copia de seguridad de la importación" });
      within(notice).getByRole("button", { name: "Cerrar" }).focus();

      fireEvent.click(within(notice).getByRole("button", { name: "Cerrar" }));

      expect(screen.queryByRole("region", { name: "Copia de seguridad de la importación" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Importar" })).toHaveFocus();
    });

    it.each([
      ["settings", { kind: "settings-import", settings: editableSettings }, { importToken: "s", fileName: "settings.json", detectedType: "settings" }],
      ["beepers", { kind: "beepers-import", recordCount: 1, importedRecordCount: 0 }, { importToken: "b", fileName: "beepers.json", detectedType: "beepers", recordCount: 1, importedBeeperRecordCount: 0, teamCount: 0, currentBeeperRecordCount: 0 }]
    ])("does not point to a restorable backup after a %s-only JSON import", async (_name, confirmResult, preview) => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({ kind: "json-preview", preview });
      window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue(confirmResult);
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();

      fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));

      await screen.findByText("Importación completada.");
      expect(screen.queryByRole("region", { name: "Copia de seguridad de la importación" })).not.toBeInTheDocument();
    });

    it("shows the backup notice after a contacts JSON import", async () => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
        kind: "json-preview",
        preview: { importToken: "contacts-json", fileName: "contacts.json", detectedType: "contacts", recordCount: 1, currentRecordCount: 2 }
      });
      window.hospitalDirectory.confirmJsonImport = vi.fn().mockResolvedValue({ kind: "contacts-import", result: defaultJsonImportResult });
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();

      fireEvent.click(await screen.findByRole("button", { name: "Importar archivo" }));

      expect(await screen.findByRole("region", { name: "Copia de seguridad de la importación" })).toBeInTheDocument();
    });

    it.each([
      ["could not be recorded", { recordFailed: true }],
      ["lost the buscas", { beeperImportStatus: { status: "partial-failure", parsedCellCount: 1 } }]
    ])("does not claim a clean import when a spreadsheet import %s", async (_name, override) => {
      window.hospitalDirectory.importCsvDataset = vi.fn().mockResolvedValue({
        contacts: defaultContacts, settings: editableSettings, recordCount: 1, warningCount: 0, invalidRowCount: 0,
        createdCount: 1, updatedCount: 0, conflictCount: 0, rowIssues: [],
        beeperImportStatus: { status: "not-applicable", parsedCellCount: 0 }, ...override
      });
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();
      fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
      fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

      await waitFor(() => expect(window.hospitalDirectory.importCsvDataset).toHaveBeenCalled());
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(screen.queryByRole("region", { name: "Copia de seguridad de la importación" })).not.toBeInTheDocument();
    });

    it("clears the backup notice when another file is picked", async () => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn()
        .mockResolvedValueOnce({ kind: "csv-preview", preview: { ...defaultCsvPreview, conflictCount: 0, conflictedRecords: [] } })
        .mockResolvedValueOnce({ kind: "cancelled" });
      renderPage();
      await screen.findByText("Datos e importación");
      await openImportPicker();
      fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
      fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);
      await screen.findByRole("region", { name: "Copia de seguridad de la importación" });

      await openImportPicker();

      await waitFor(() => expect(screen.queryByRole("region", { name: "Copia de seguridad de la importación" })).not.toBeInTheDocument());
    });
  });

  it("keeps focus on the spreadsheet import status while the confirmation is applying", async () => {
    let resolveImport!: (result: unknown) => void;
    window.hospitalDirectory.importCsvDataset = vi.fn().mockReturnValue(new Promise((resolve) => { resolveImport = resolve; }));
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    const status = await screen.findByText("Importando la hoja de cálculo…");
    expect(status).toHaveFocus();
    resolveImport({
      contacts: defaultContacts,
      settings: editableSettings,
      recordCount: defaultContacts.records.length,
      warningCount: 0,
      invalidRowCount: 0,
      createdCount: 0,
      updatedCount: 0,
      beeperImportStatus: { status: "not-applicable", parsedCellCount: 0 }
    });
  });

  it("reloads the imported data and warns when the import could not be recorded", async () => {
    window.hospitalDirectory.importCsvDataset = vi.fn().mockResolvedValue({
      contacts: {
        ...defaultContacts,
        records: [{ ...defaultContacts.records[0]!, id: "cnt_csv_imported", displayName: "Directorio CSV" }]
      },
      settings: editableSettings,
      recordCount: 1,
      warningCount: 0,
      invalidRowCount: 0,
      createdCount: 1,
      updatedCount: 0,
      conflictCount: 0,
      rowIssues: [],
      beeperImportStatus: { status: "not-applicable", parsedCellCount: 0 },
      recordFailed: true
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    expect(
      await screen.findByText("La importación se aplicó, pero no se pudo registrar por completo. Los datos ya están actualizados.")
    ).toBeInTheDocument();
    expect(useAppStore.getState().contacts?.records[0]?.displayName).toBe("Directorio CSV");
    expect(screen.queryByText(/Importación completada/)).not.toBeInTheDocument();
  });

  it("warns, and closes the preview, when the import was applied but rejected afterwards", async () => {
    window.hospitalDirectory.importCsvDataset = vi.fn().mockRejectedValue(
      "La importación se aplicó, pero no se pudo registrar por completo. Cierra y vuelve a abrir la aplicación para ver el resultado."
    );

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    expect(
      await screen.findByText("La importación se aplicó, pero no se pudo registrar por completo. Cierra y vuelve a abrir la aplicación para ver el resultado.")
    ).toBeInTheDocument();
    expect(screen.getByText("Aviso:")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Confirmar importación/ })).not.toBeInTheDocument();
  });

  it("shows an error, and closes the preview whose token was consumed, when the import was rejected with nothing applied", async () => {
    window.hospitalDirectory.importCsvDataset = vi.fn().mockRejectedValue("El archivo no contiene filas válidas para importar. Elige otro archivo.");

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    expect(
      await screen.findByText("No se pudo importar el archivo seleccionado. El archivo no contiene filas válidas para importar. Elige otro archivo.")
    ).toBeInTheDocument();
    expect(screen.queryByText("Aviso:")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Confirmar importación/ })).not.toBeInTheDocument();
  });

  it("surfaces partial beeper import failure after contacts import succeeds", async () => {
    window.hospitalDirectory.importCsvDataset = vi.fn().mockResolvedValue({
      contacts: {
        ...defaultContacts,
        records: [
          {
            ...defaultContacts.records[0]!,
            id: "cnt_csv_imported",
            displayName: "Directorio CSV"
          }
        ]
      },
      settings: editableSettings,
      recordCount: defaultContacts.records.length + 1,
      warningCount: 0,
      invalidRowCount: 0,
      createdCount: 1,
      updatedCount: 0,
      conflictCount: 0,
      rowIssues: [],
      beeperImportStatus: {
        status: "partial-failure",
        parsedCellCount: 1,
        message: "No se pudieron guardar los buscas importados."
      }
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    expect(
      await screen.findByText("Contactos importados; no se pudieron guardar los buscas.")
    ).toBeInTheDocument();
    expect(screen.queryByText(/Importación completada/)).not.toBeInTheDocument();
  });

  it("passes selected conflict policies when confirming a spreadsheet import", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        importToken: "csv-token-conflict",
        fileName: "conflicts.csv",
        totalRowCount: 1,
        validRowCount: 1,
        invalidRowCount: 0,
        warningCount: 0,
        recordCount: 1,
        mergedRecordCount: defaultContacts.records.length,
        createdCount: 0,
        updatedCount: 1,
        typeCounts: { service: 1 },
        areaCounts: {},
        rowIssues: [],
        warnings: [],
        previewRows: [
          {
            rowNumber: 2,
            status: "accepted",
            displayName: "Mostrador importado",
            type: "service"
          }
        ],
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              id: "import-1",
              type: "service",
              displayName: "Mostrador importado",
              department: "Admisión",
              status: "active",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecord: {
              id: "existing-1",
              type: "service",
              displayName: "Mostrador actual",
              department: "Admisión",
              status: "active",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id",
            selectedPolicy: "merge-fields"
          }
        ]
      }
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Conflictos (1)")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Combinar" })).toBeChecked();

    fireEvent.click(screen.getByRole("radio", { name: "Sobrescribir" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    await waitFor(() => {
      expect(window.hospitalDirectory.importCsvDataset).toHaveBeenCalledWith(
        "csv-token-conflict",
        [{ recordIndex: 0, policy: "overwrite" }]
      );
    });
  });

  describe("conflict policy count recompute", () => {
    // The conflicts start on Omitir, not on the default, so that choosing
    // another policy is a change the recompute has to follow.
    const makeConflict = (recordIndex: number) => ({
      recordIndex,
      importedRecord: {
        id: `import-${recordIndex}`,
        type: "service" as const,
        displayName: `Mostrador importado ${recordIndex}`,
        status: "active" as const,
        phones: [],
        emails: [],
        socials: []
      },
      matchingRecord: {
        id: `existing-${recordIndex}`,
        type: "service" as const,
        displayName: `Mostrador actual ${recordIndex}`,
        status: "active" as const,
        phones: [],
        emails: [],
        socials: []
      },
      matchingRecordIndex: recordIndex,
      matchingRecordSource: "existing" as const,
      conflictType: "external-id-match" as const,
      conflictReasonKey: "conflict_reason.external_id",
      selectedPolicy: "skip" as const
    });

    const buildConflictResponse = (conflictCount: number, importToken = "csv-token-counts") => ({
        kind: "csv-preview" as const,
        preview: {
          ...defaultCsvPreview,
          importToken,
          fileName: `${importToken}.csv`,
          totalRowCount: conflictCount,
          validRowCount: conflictCount,
          createdCount: 0,
          updatedCount: conflictCount,
          unchangedCount: 0,
          conflictCount,
          conflictedRecords: Array.from({ length: conflictCount }, (_, index) => makeConflict(index))
        }
    });

    const mockConflictPreview = (conflictCount: number) => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue(buildConflictResponse(conflictCount));
    };

    const counts = (updatedCount: number, unchangedCount: number, extra: { createdCount?: number; mergedRecordCount?: number } = {}) => ({
      createdCount: extra.createdCount ?? 0,
      updatedCount,
      unchangedCount,
      mergedRecordCount: extra.mergedRecordCount ?? 1
    });

    const expectUpdated = (value: string) =>
      waitFor(() => {
        expect(screen.getByText("Actualizaciones").parentElement).toHaveTextContent(value);
      });

    it("applies updated and unchanged counts from the recompute across merge, overwrite and skip", async () => {
      mockConflictPreview(1);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn(async (_token, policies) => {
        const policy = policies?.[0]?.policy;
        if (policy === "merge-fields") return counts(0, 1);
        if (policy === "overwrite") return counts(1, 0);
        return counts(0, 0);
      });

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));
      await expectUpdated("0");
      expect(await screen.findByText("1 registro sin cambios")).toBeInTheDocument();
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenLastCalledWith(
        "csv-token-counts",
        [{ recordIndex: 0, policy: "merge-fields" }]
      );

      fireEvent.click(screen.getByRole("radio", { name: "Sobrescribir" }));
      await expectUpdated("1");
      expect(await screen.findByText("0 registros sin cambios")).toBeInTheDocument();

      fireEvent.click(screen.getByRole("radio", { name: "Omitir" }));
      await expectUpdated("0");
      expect(screen.getByText("0 registros sin cambios")).toBeInTheDocument();
    });

    it("ignores an older response and skips queued calls that were superseded", async () => {
      mockConflictPreview(1);
      const pending: Array<(value: ReturnType<typeof counts>) => void> = [];
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn(
        () => new Promise((resolve) => { pending.push(resolve); })
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));
      await waitFor(() => expect(pending).toHaveLength(1));
      fireEvent.click(screen.getByRole("radio", { name: "Sobrescribir" }));
      fireEvent.click(screen.getByRole("radio", { name: "Omitir" }));
      // Calls never overlap: the later two wait behind the first. Flush so a
      // broken queue (which would call at once) has had time to do so.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenCalledTimes(1);

      pending[0]!(counts(9, 9));
      await waitFor(() => expect(pending).toHaveLength(2));
      // The middle call was superseded before it started, so it never hit IPC.
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenCalledTimes(2);
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenLastCalledWith(
        "csv-token-counts",
        [{ recordIndex: 0, policy: "skip" }]
      );
      expect(screen.getByText("Actualizaciones").parentElement).toHaveTextContent("1");

      pending[1]!(counts(0, 0));
      await expectUpdated("0");
    });

    it("lets the preview close while counts recompute, with Confirmar still held, and after the recompute fails", async () => {
      mockConflictPreview(1);
      const pending: Array<{ reject: (error: Error) => void }> = [];
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn(
        () => new Promise((_, reject) => { pending.push({ reject }); })
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));
      await waitFor(() => expect(pending).toHaveLength(1));
      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeEnabled();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();

      await act(async () => {
        pending[0]!.reject(new Error("late failure"));
      });

      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeEnabled();
    });

    it("ignores a recompute that settles after another file replaced the preview", async () => {
      window.hospitalDirectory.pickAndImportDataset = vi.fn()
        .mockResolvedValueOnce(buildConflictResponse(1, "token-a"))
        .mockResolvedValueOnce(buildConflictResponse(1, "token-b"));
      const rejectA: Array<(error: Error) => void> = [];
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn((token) =>
        token === "token-a"
          ? new Promise((_, reject) => { rejectA.push(reject); })
          : Promise.resolve(counts(0, 1))
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();
      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));
      await waitFor(() => expect(rejectA).toHaveLength(1));

      await openImportPicker();
      expect(await screen.findByText("token-b.csv")).toBeInTheDocument();
      await act(async () => {
        rejectA[0]!(new Error("late failure of A"));
      });

      expect(screen.queryByText("No se pudieron recalcular los recuentos.")).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
      expect(screen.queryByText("Recalculando recuentos…")).not.toBeInTheDocument();
      expect(window.hospitalDirectory.cancelCsvImportPreview).toHaveBeenCalledWith("token-a");

      fireEvent.click(screen.getByRole("radio", { name: "Combinar" }));
      await waitFor(() => expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled());
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenLastCalledWith(
        "token-b",
        [{ recordIndex: 0, policy: "merge-fields" }]
      );
    });

    it("explains an expired import and offers no retry", async () => {
      mockConflictPreview(1);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn().mockRejectedValue(
        "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo."
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();
      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));

      expect(await screen.findByText("La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });

    it.each([
      "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.",
      "El archivo no contiene filas válidas para importar. Elige otro archivo.",
      "Los conflictos no tienen un formato válido. Vuelve a seleccionar el archivo.",
      "Hay decisiones de conflicto para filas que ya no tienen conflicto. Vuelve a seleccionar el archivo."
    ])("offers no retry, and gives the instruction once, for the recount rejection: %s", async (reason) => {
      mockConflictPreview(1);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn().mockRejectedValue(reason);

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();
      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));

      expect(await screen.findByText(reason)).toBeInTheDocument();
      expect(screen.getAllByText(reason)).toHaveLength(1);
      expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
    });

    it("removes the retry as soon as a new policy change starts so it cannot drop that change", async () => {
      mockConflictPreview(300);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn()
        .mockRejectedValueOnce(new Error("boom"))
        .mockResolvedValue(counts(0, 1));

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();
      fireEvent.click(await screen.findByRole("button", { name: "Omitir a todos" }));
      expect(await screen.findByRole("button", { name: "Reintentar" })).toBeInTheDocument();

      // 300 conflicts yield mid-loop; the retry must already be gone by then.
      fireEvent.click(policyRadios("Combinar")[0]!);
      expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();

      await waitFor(() => expect(policyRadios("Combinar")[0]).toBeChecked());
      await waitFor(() => expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled());
    });

    it("holds the confirmation and closing from the moment a policy change starts until its counts arrive", async () => {
      mockConflictPreview(300);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn().mockResolvedValue(counts(0, 1));

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      await waitFor(() => expect(policyRadios("Combinar")[0]).toBeDefined());
      // 300 conflicts yield mid-loop, so the change is not applied in the same tick.
      fireEvent.click(policyRadios("Combinar")[0]!);

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeDisabled();
      await waitFor(() => expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled());
      // Cerrar re-enables inside a transition, Confirmar by a plain update, so it can land later.
      await waitFor(() => expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeEnabled());
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenCalledTimes(1);
    });

    it("updates the Altas and Total final cards from the recompute", async () => {
      mockConflictPreview(1);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn().mockResolvedValue(
        counts(1, 0, { createdCount: 4, mergedRecordCount: 77 })
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();
      fireEvent.click(await screen.findByRole("radio", { name: "Sobrescribir" }));

      await waitFor(() => expect(screen.getByText("Altas").parentElement).toHaveTextContent("4"));
      expect(screen.getByText("Total final").parentElement).toHaveTextContent("77");
    });

    it("keeps the new policies, blocks import and offers a retry when the recompute fails", async () => {
      mockConflictPreview(1);
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn()
        .mockRejectedValueOnce(new Error("boom"))
        .mockResolvedValueOnce(counts(0, 1));

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      fireEvent.click(await screen.findByRole("radio", { name: "Combinar" }));

      expect(await screen.findByText("No se pudieron recalcular los recuentos.")).toBeInTheDocument();
      expect(screen.getAllByRole("status").some((region) =>
        region.textContent === "No se pudieron recalcular los recuentos")).toBe(true);
      expect(screen.getByText("Actualizaciones").parentElement).toHaveTextContent("1");
      expect(screen.getByRole("radio", { name: "Combinar" })).toBeChecked();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();

      fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));

      await expectUpdated("0");
      expect(window.hospitalDirectory.resolveCsvImportCounts).toHaveBeenLastCalledWith(
        "csv-token-counts",
        [{ recordIndex: 0, policy: "merge-fields" }]
      );
      expect(screen.queryByText("No se pudieron recalcular los recuentos.")).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled();
    });

    it("applies the policy at once, disables import and closing while counts recompute, and warns on close afterwards", async () => {
      mockConflictPreview(1);
      let resolveCounts: (value: ReturnType<typeof counts>) => void = () => {};
      window.hospitalDirectory.resolveCsvImportCounts = vi.fn(
        () => new Promise((resolve) => { resolveCounts = resolve; })
      );

      renderPage();
      expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
      await openImportPicker();

      fireEvent.click(await screen.findByRole("radio", { name: "Sobrescribir" }));

      await waitFor(() => expect(screen.getByRole("radio", { name: "Sobrescribir" })).toBeChecked());
      const confirm = screen.getByRole("button", { name: /Confirmar importación/ });
      expect(confirm).toBeDisabled();
      await waitFor(() => expect(confirm).toHaveAccessibleDescription("Recalculando recuentos…"));
      expect(screen.getByText("Actualizaciones").parentElement?.parentElement).toHaveAttribute("aria-busy", "true");

      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeEnabled();

      await act(async () => {
        resolveCounts(counts(0, 1));
      });
      await expectUpdated("0");
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled();
      fireEvent.click(screen.getByRole("button", { name: "Cerrar vista previa" }));
      expect(await screen.findByText(/Has cambiado la decisión de algún conflicto/)).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
      expect(screen.queryByText("Recalculando recuentos…")).not.toBeInTheDocument();
    });
  });

  it("allows a partial import when the preview contains some invalid rows alongside valid rows", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        importToken: "csv-token-invalid",
        fileName: "broken.csv",
        totalRowCount: 2,
        validRowCount: 1,
        invalidRowCount: 1,
        warningCount: 0,
        recordCount: 1,
        mergedRecordCount: defaultContacts.records.length,
        createdCount: 0,
        updatedCount: 1,
        typeCounts: {
          person: 1
        },
        areaCounts: {},
        rowIssues: [
          {
            rowNumber: 3,
            displayName: "Fila rota",
            messages: ["El tipo es obligatorio."]
          }
        ],
        warnings: [],
        previewRows: [
          {
            rowNumber: 2,
            status: "accepted",
            displayName: "Registro válido",
            type: "person",
            phone1Number: "11111"
          },
          {
            rowNumber: 3,
            status: "rejected",
            displayName: "Fila rota",
            errorMessages: ["El tipo es obligatorio."]
          }
        ]
      }
    });
    window.hospitalDirectory.importCsvDataset = vi.fn().mockResolvedValue({
      contacts: {
        ...defaultContacts,
        records: [
          {
            ...defaultContacts.records[0]!,
            id: "cnt_csv_partial",
            displayName: "Registro válido"
          }
        ]
      },
      settings: editableSettings,
      recordCount: defaultContacts.records.length,
      warningCount: 0,
      invalidRowCount: 1,
      createdCount: 0,
      updatedCount: 1,
      conflictCount: 0,
      beeperImportStatus: { status: "not-applicable", parsedCellCount: 0 },
      rowIssues: [
        {
          rowNumber: 3,
          displayName: "Fila rota",
          messages: ["El tipo es obligatorio."]
        }
      ]
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(await screen.findByText(/1 fila rechazada se omitirá al importar/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));

    expect(
      await screen.findByText((content) =>
        content.includes("Se omitirá 1 fila rechazada") && content.includes("copia de seguridad")
      )
    ).toBeInTheDocument();

    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);

    await waitFor(() => {
      expect(window.hospitalDirectory.importCsvDataset).toHaveBeenCalledWith("csv-token-invalid", []);
    });
    expect(
      await screen.findByText("Importación completada. 0 altas y 1 actualización. Se omitió 1 fila rechazada.")
    ).toBeInTheDocument();
  });

  it("still blocks import confirmation when the preview has zero valid rows", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        importToken: "csv-token-all-invalid",
        fileName: "all-broken.csv",
        totalRowCount: 1,
        validRowCount: 0,
        invalidRowCount: 1,
        warningCount: 0,
        recordCount: 0,
        mergedRecordCount: defaultContacts.records.length,
        createdCount: 0,
        updatedCount: 0,
        parsedBeepersCellCount: 0,
        typeCounts: {},
        areaCounts: {},
        rowIssues: [
          {
            rowNumber: 2,
            displayName: "Fila rota",
            messages: ["El tipo es obligatorio."]
          }
        ],
        warnings: [],
        previewRows: [
          {
            rowNumber: 2,
            status: "rejected",
            displayName: "Fila rota",
            errorMessages: ["El tipo es obligatorio."]
          }
        ]
      }
    });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(await screen.findByText(/Hay 1 fila con errores que no se importará/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    expect(window.hospitalDirectory.importCsvDataset).not.toHaveBeenCalled();
  });

  it("distinguishes source cells from distinct buscas in the confirmation dialog", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        importToken: "ods-token",
        fileName: "buscas.ods",
        totalRowCount: 1,
        validRowCount: 1,
        invalidRowCount: 0,
        warningCount: 0,
        recordCount: 1,
        mergedRecordCount: 1,
        createdCount: 1,
        updatedCount: 0,
        parsedBeepersCellCount: 231,
        incomingBeeperRecordCount: 130,
        currentBeeperRecordCount: 623,
        typeCounts: {},
        areaCounts: {},
        rowIssues: [],
        warnings: [],
        previewRows: []
      }
    });
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));

    const dialog = await screen.findByRole("dialog", { name: "Confirmar importación de agenda" });
    expect(dialog).toHaveTextContent("Se completarán los datos que falten en los buscas guardados que estén en el archivo y se añadirán los nuevos; el archivo tiene 130 buscas. El archivo tenía 231 números de busca; 101 estaban repetidos y se guardarán una sola vez. Los buscas importados anteriormente que no estén en el archivo se conservarán.");
  });

  it("clears the previous CSV preview when a new selection is canceled", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi
      .fn()
      .mockResolvedValueOnce({
        kind: "csv-preview",
        preview: {
          importToken: "csv-token-first",
          fileName: "directory.csv",
          totalRowCount: 2,
          validRowCount: 2,
          invalidRowCount: 0,
          warningCount: 0,
          recordCount: 2,
          mergedRecordCount: defaultContacts.records.length + 2,
          createdCount: 2,
          updatedCount: 0,
          typeCounts: {
            person: 2
          },
          areaCounts: {},
          rowIssues: [],
          warnings: [],
          previewRows: [
            {
              rowNumber: 2,
              status: "accepted",
              displayName: "Registro A",
              type: "person",
              phone1Number: "11111"
            },
            {
              rowNumber: 3,
              status: "accepted",
              displayName: "Registro B",
              type: "person",
              phone1Number: "22222"
            }
          ]
        }
      })
      .mockResolvedValueOnce({ kind: "cancelled" });

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();

    await openImportPicker();

    await waitFor(() => {
      expect(screen.queryByText("Vista previa importación")).not.toBeInTheDocument();
    });
    expect(screen.queryByText("Selección cancelada.")).not.toBeInTheDocument();
  });

  // The dedicated "Restaurar esta copia de seguridad"
  // button/list and its restoreBackup() IPC call site were removed from this
  // component — restoring an old backup is now done via the unified
  // "Importar" picker (a .json pick already performs a full replace, which
  // functionally IS a restore; see the "imports a JSON dataset..." test
  // above). The restoreBackup IPC channel itself is unchanged/untouched.

  it("does NOT call listBackups in recovery mode (contacts null, settings present)", async () => {
    // FIX 2 regression lock: loadBackups must only fire when BOTH contacts AND
    // settings are present. In recovery mode contacts is null, so the backup
    // panel is hidden by the render gate — issuing listBackups IPC is wasted work.
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      recovery: {
        reason: "invalid-contacts-json",
        contactsFilePath: "/data/contacts.json",
        message: "Failed to parse"
      },
      settings: editableSettings
    });

    renderPage();

    // Wait for the bootstrap to complete (store moves to success with contacts=null)
    await waitFor(() => {
      expect(useAppStore.getState().bootstrapStatus).toBe("success");
    });
    await waitFor(() => {
      expect(useAppStore.getState().isLoading).toBe(false);
    });

    expect(window.hospitalDirectory.listBackups).not.toHaveBeenCalled();
  });

  it("calls listBackups in normal mode (contacts AND settings both present)", async () => {
    // Ensure the happy path: both contacts and settings non-null → listBackups fires.
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(1);
  });

  it("moves focus to the panel heading when the CSV import preview panel opens", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    // useLayoutEffect fires synchronously after the DOM update — no timer involved
    await waitFor(() => {
      const heading = screen.getByRole("heading", { name: "directory.csv" });
      expect(document.activeElement).toBe(heading);
    });
  });

  it("returns focus to the trigger button when the CSV preview panel closes", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();

    const triggerButton = screen.getByRole("button", { name: "Importar" });
    await openImportPicker();
    await screen.findByText("Vista previa importación");

    fireEvent.click(screen.getByRole("button", { name: "Cerrar vista previa" }));

    await waitFor(() => {
      expect(document.activeElement).toBe(triggerButton);
    });
  });

  it("cancels a pending spreadsheet preview when the section unmounts", async () => {
    const page = renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();

    page.unmount();

    expect(window.hospitalDirectory.cancelCsvImportPreview).toHaveBeenCalledWith("csv-token-1");
  });

  it("cancels a pending JSON preview when the section unmounts", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "json-preview",
      preview: { importToken: "json-token-unmount", fileName: "contacts.json", detectedType: "contacts", recordCount: 1, currentRecordCount: 1 }
    });
    const page = renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByRole("dialog")).toBeInTheDocument();

    page.unmount();

    expect(window.hospitalDirectory.cancelJsonImport).toHaveBeenCalledWith("json-token-unmount");
  });

  it("does NOT re-issue listBackups when contacts change after initial load (backupsRequestedRef guard)", async () => {
    // Regression lock for the loaded-once guarantee: after the initial load,
    // subsequent store mutations (e.g. after a JSON import) update contacts,
    // which is now in the effect deps. The backupsRequestedRef guard must
    // prevent listBackups from firing a second time.
    renderPage();

    // Wait for initial load to complete
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(1);

    // Simulate a contacts mutation (e.g. post-import store update)
    const mutatedContacts = {
      ...defaultContacts,
      records: defaultContacts.records.slice(0, 1)
    };
    useAppStore.setState({ contacts: mutatedContacts });

    // Give React time to flush any effects triggered by the state change
    await waitFor(() => {
      expect(useAppStore.getState().contacts).toBe(mutatedContacts);
    });

    // listBackups must still be 1 — the ref guard prevented a second call
    expect(window.hospitalDirectory.listBackups).toHaveBeenCalledTimes(1);
  });

  it("shows error UI and does not hang spinner when bootstrap fails (bootstrap-error early-out)", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockRejectedValue(new Error("bridge error"));

    renderPage();

    // Spinner must stop
    await waitFor(() => {
      const status = screen.getByRole("status");
      expect(status).not.toHaveAttribute("aria-busy", "true");
    });

    // Error text is shown, not the spinner text
    expect(screen.queryByText(/Cargando importación/)).not.toBeInTheDocument();
    // listBackups must never be called
    expect(window.hospitalDirectory.listBackups).not.toHaveBeenCalled();
  });

  // ---------------------------------------------------------------------------
  // Import P1 UX fixes
  // ---------------------------------------------------------------------------

  it("shows analysis spinner while pickAndImportDataset is pending", async () => {
    // Intercept with a never-resolving promise so the "processing" status region stays visible
    let resolvePick!: (value: unknown) => void;
    const pendingPick = new Promise((resolve) => { resolvePick = resolve; });
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockReturnValue(pendingPick);

    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();

    await openImportPicker();

    // Spinner must appear while promise is in flight
    expect(await screen.findByText(/Seleccionando y analizando el archivo/)).toBeInTheDocument();
    const spinnerStatus = screen.getByRole("status");
    expect(spinnerStatus).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cancelar análisis" })).not.toBeInTheDocument();

    // Resolve to avoid state-update-after-unmount warning
    resolvePick({ kind: "cancelled" });
  });

  it("shows conflicts in the preview without a duplicate toast", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        importToken: "csv-conflict-toast",
        fileName: "conflicts.csv",
        detectedFormat: "exportación cruda",
        detectionConfidence: "high",
        totalRowCount: 2,
        validRowCount: 2,
        invalidRowCount: 0,
        warningCount: 0,
        recordCount: 2,
        mergedRecordCount: 2,
        createdCount: 0,
        updatedCount: 2,
        typeCounts: {},
        areaCounts: {},
        rowIssues: [],
        warnings: [],
        previewRows: [],
        beepersSkippedRowCount: 0,
        socialHandleSkippedRowCount: 0,
        parsedBeepersCellCount: 0,
        conflictCount: 2,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: { id: "ci-0", displayName: "Contacto A", phones: [], emails: [], socials: [] },
            matchingRecord: { id: "ce-0", displayName: "Existente A", phones: [], emails: [], socials: [] },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id"
          },
          {
            recordIndex: 1,
            importedRecord: { id: "ci-1", displayName: "Contacto B", phones: [], emails: [], socials: [] },
            matchingRecord: { id: "ce-1", displayName: "Existente B", phones: [], emails: [], socials: [] },
            matchingRecordIndex: 1,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id"
          }
        ]
      }
    });

    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    // Wait for the preview panel to load
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();

    // "Todo listo" must NOT appear when there are conflicts to resolve
    expect(screen.queryByText(/Todo listo/)).not.toBeInTheDocument();

    expect(screen.getByText(/Todas se combinarán por defecto/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Omitir a todos" }));

    await waitFor(() => expect(policyRadios("Omitir")[0]).toBeChecked());
    for (const radio of policyRadios("Omitir")) {
      expect(radio).toBeChecked();
    }
    expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    expect(await screen.findByText(/Conflictos: 2 se omitirán/)).toBeInTheDocument();
  });

  it("preselects Combinar for every conflict the backend resolved and confirms them without any click", async () => {
    const conflict = (index: number) => ({
      recordIndex: index,
      importedRecord: { id: `ci-${index}`, displayName: `Contacto ${index}`, phones: [], emails: [], socials: [] },
      matchingRecord: { id: `ce-${index}`, displayName: `Existente ${index}`, phones: [], emails: [], socials: [] },
      matchingRecordIndex: index,
      matchingRecordSource: "existing",
      conflictType: "external-id-match",
      conflictReasonKey: "conflict_reason.external_id",
      selectedPolicy: "merge-fields"
    });
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        ...defaultCsvPreview,
        importToken: "csv-default-merge",
        fileName: "agenda.ods",
        totalRowCount: 2,
        validRowCount: 2,
        recordCount: 2,
        mergedRecordCount: 2,
        createdCount: 0,
        updatedCount: 2,
        conflictCount: 2,
        conflictedRecords: [conflict(0), conflict(1)]
      }
    });
    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    expect(await screen.findByText("Conflictos (2)")).toBeInTheDocument();
    for (const radio of policyRadios("Combinar")) {
      expect(radio).toBeChecked();
    }
    expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));

    expect(await screen.findByText(/Conflictos: 2 se combinarán\./)).toBeInTheDocument();
    expect(screen.queryByText(/Conflictos:.*se (sobrescribir|omitir)/)).not.toBeInTheDocument();
    fireEvent.click((await screen.findAllByRole("button", { name: "Confirmar importación" })).at(-1)!);
    await waitFor(() => expect(window.hospitalDirectory.importCsvDataset).toHaveBeenCalledWith("csv-default-merge", [
      { recordIndex: 0, policy: "merge-fields" },
      { recordIndex: 1, policy: "merge-fields" }
    ]));
  });

  it("lists the conflict decisions before the buscas text and warns about lost data only when something is overwritten", async () => {
    const conflict = {
      recordIndex: 0,
      importedRecord: { id: "ci-0", displayName: "Contacto A", phones: [], emails: [], socials: [] },
      matchingRecord: { id: "ce-0", displayName: "Existente A", phones: [], emails: [], socials: [] },
      matchingRecordIndex: 0,
      matchingRecordSource: "existing",
      conflictType: "external-id-match",
      conflictReasonKey: "conflict_reason.external_id",
      selectedPolicy: "merge-fields"
    };
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        ...defaultCsvPreview,
        importToken: "csv-dialog-order",
        fileName: "agenda.ods",
        conflictCount: 1,
        conflictedRecords: [conflict],
        parsedBeepersCellCount: 2,
        incomingBeeperRecordCount: 2,
        currentBeeperRecordCount: 3
      }
    });
    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    fireEvent.click(await screen.findByRole("button", { name: /Confirmar importación/ }));
    const merging = await screen.findByRole("dialog", { name: "Confirmar importación de agenda" });
    const text = merging.textContent ?? "";
    expect(text.indexOf("Conflictos: 1 se combinará.")).toBeGreaterThan(-1);
    expect(text.indexOf("Conflictos: 1 se combinará.")).toBeLessThan(text.indexOf("Se completarán los datos que falten"));
    expect(text).not.toContain("Los datos actuales se perderán.");
    expect(within(merging).getByRole("button", { name: "Confirmar importación" })).not.toHaveClass("state-destructive");
    fireEvent.click(within(merging).getByRole("button", { name: "Cancelar" }));

    fireEvent.click(await screen.findByRole("radio", { name: "Sobrescribir" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
    const overwriting = await screen.findByRole("dialog", { name: "Confirmar importación de agenda" });
    expect(overwriting).toHaveTextContent("Conflictos: 1 se sobrescribirá. Los datos actuales se perderán.");
    expect(within(overwriting).getByRole("button", { name: "Confirmar importación" })).toHaveClass("state-destructive");
  });

  it("keeps only the latest policy when a 5000-conflict batch is replaced", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        ...defaultCsvPreview,
        importToken: "csv-conflict-replacement",
        totalRowCount: 5_000,
        validRowCount: 5_000,
        recordCount: 5_000,
        createdCount: 0,
        updatedCount: 5_000,
        warningCount: 0,
        warnings: [],
        previewRows: [],
        conflictCount: 5_000,
        conflictedRecords: Array.from({ length: 5_000 }, (_, recordIndex) => ({
          recordIndex,
          importedRecord: {
            id: `imported-${recordIndex}`,
            displayName: `Importado ${recordIndex}`,
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            id: `existing-${recordIndex}`,
            displayName: `Existente ${recordIndex}`,
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: recordIndex,
          matchingRecordSource: "existing" as const,
          conflictType: "external-id-match" as const,
          conflictReasonKey: "conflict_reason.external_id" as const
        }))
      }
    });

    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Conflictos (5000)")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Omitir a todos" }));
    fireEvent.click(screen.getByRole("button", { name: "Combinar a todos" }));

    await waitFor(() => expect(policyRadios("Combinar")[0]).toBeChecked());
    for (const radio of policyRadios("Combinar")) {
      expect(radio).toBeChecked();
    }
  });

  it("preserves a 5000-conflict bulk policy when one conflict is immediately overridden", async () => {
    window.hospitalDirectory.pickAndImportDataset = vi.fn().mockResolvedValue({
      kind: "csv-preview",
      preview: {
        ...defaultCsvPreview,
        importToken: "csv-conflict-override",
        totalRowCount: 5_000,
        validRowCount: 5_000,
        recordCount: 5_000,
        createdCount: 0,
        updatedCount: 5_000,
        warningCount: 0,
        warnings: [],
        previewRows: [],
        conflictCount: 5_000,
        conflictedRecords: Array.from({ length: 5_000 }, (_, recordIndex) => ({
          recordIndex,
          importedRecord: { id: `imported-${recordIndex}`, displayName: `Importado ${recordIndex}`, phones: [], emails: [], socials: [] },
          matchingRecord: { id: `existing-${recordIndex}`, displayName: `Existente ${recordIndex}`, phones: [], emails: [], socials: [] },
          matchingRecordIndex: recordIndex,
          matchingRecordSource: "existing" as const,
          conflictType: "external-id-match" as const,
          conflictReasonKey: "conflict_reason.external_id" as const
        }))
      }
    });

    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();
    expect(await screen.findByText("Conflictos (5000)")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Omitir a todos" }));
    fireEvent.click(policyRadios("Combinar")[0]!);

    await waitFor(() => expect(policyRadios("Combinar")[0]).toBeChecked());
    for (const radio of policyRadios("Omitir").slice(1)) {
      expect(radio).toBeChecked();
    }
  });

  it("confidence note shown in panel, not in toast, when detectionConfidence is not 'high'", async () => {
    // Default mock already has detectionConfidence="medium" and conflictCount=0.
    // Confidence note moved from toast to panel.
    renderPage();
    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    await openImportPicker();

    // Wait for panel to appear (preview received)
    expect(await screen.findByText("Vista previa importación")).toBeInTheDocument();

    // Confidence note appears in the panel (amber paragraph).
    expect(screen.getByText(/Confianza media en la detección del formato\. Revisa la vista previa\./)
    ).toBeInTheDocument();

    // The panel carries the confidence note without another alert.
    const alerts = screen
      .queryAllByRole("alert")
      .filter((el) => el.textContent?.includes("Confianza media"));
    expect(alerts).toHaveLength(0);
  });

  // ---------------------------------------------------------------------------
  // The backups list (with the earlier "Mostrar más"
  // bounded-list toggle) is REMOVED. It is replaced with a single "Última
  // copia de seguridad: <fecha>" indicator derived client-side from the same
  // listBackups() data. No per-backup filename/size/restore row is rendered
  // anymore, and restoring an old backup is done via "Importar" instead.
  // ---------------------------------------------------------------------------

  const buildBackupList = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      fileName: `contacts-${count - index}.json`,
      createdAt: new Date(2026, 0, count - index).toISOString(),
      sizeBytes: 1024 * (index + 1)
    }));

  it("shows a single 'Última copia de seguridad' date indicator, no per-backup list rows", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(await screen.findByText(/Última copia de seguridad:/)).toBeInTheDocument();

    // No backup filename/size rows, and no restore-list UI, are rendered.
    expect(screen.queryByText("contacts-1.json")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Restaurar esta copia de seguridad" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Mostrar \d+ más/ })).not.toBeInTheDocument();
  });

  it("the date shown is the MOST RECENT backup's createdAt, regardless of list order", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue([
      { fileName: "contacts-old.json", createdAt: "2026-01-01T00:00:00.000Z", sizeBytes: 100 },
      { fileName: "contacts-newest.json", createdAt: "2026-06-01T00:00:00.000Z", sizeBytes: 100 },
      { fileName: "contacts-middle.json", createdAt: "2026-03-01T00:00:00.000Z", sizeBytes: 100 }
    ]);

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    const indicator = await screen.findByText(/Última copia de seguridad:/);
    expect(indicator.textContent).toContain("jun");
  });

  it("shows an empty-state message when there are no backups yet", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue(buildBackupList(0));

    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    expect(await screen.findByText("Aún no se ha creado ninguna copia de seguridad.")).toBeInTheDocument();
    expect(screen.queryByText(/Última copia de seguridad:/)).not.toBeInTheDocument();
  });

  it("mentions the Importar picker as the way to restore an old backup", async () => {
    renderPage();

    expect(await screen.findByText("Datos e importación")).toBeInTheDocument();
    openAdvancedRecovery();
    expect(
      await screen.findByText(/Ábrela desde el botón «Importar» de arriba/)
    ).toBeInTheDocument();
  });
});
