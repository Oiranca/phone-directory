import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ConflictRecordSummary, CsvImportPreview, CsvImportPreviewWithConflicts } from "../../../shared/types/contact";
import { CsvImportPreviewPanel } from "./CsvImportPreviewPanel";

const basePreview: CsvImportPreviewWithConflicts = {
  importToken: "test-token",
  fileName: "test.csv",
  totalRowCount: 0,
  validRowCount: 0,
  invalidRowCount: 0,
  warningCount: 0,
  recordCount: 0,
  mergedRecordCount: 0,
  createdCount: 0,
  updatedCount: 0,
  unchangedCount: 0,
  beepersSkippedRowCount: 0,
  socialHandleSkippedRowCount: 0,
  parsedBeepersCellCount: 0,
  incomingBeeperRecordCount: 0,
  currentBeeperRecordCount: null,
  typeCounts: {},
  areaCounts: {},
  rowIssues: [],
  warnings: [],
  previewRows: [],
  conflictCount: 0,
  conflictedRecords: [],
};

const renderPanel = (
  preview: CsvImportPreviewWithConflicts,
  overrides: Partial<{ isImporting: boolean; isMutating: boolean; isRecomputingCounts: boolean; isCommittingPolicies: boolean }> = {}
) => {
  const onConfirm = vi.fn();
  const onClose = vi.fn();
  const onPoliciesChange = vi.fn();
  const result = render(
    <CsvImportPreviewPanel
      preview={preview}
      isImporting={overrides.isImporting ?? false}
      isMutating={overrides.isMutating ?? false}
      isRecomputingCounts={overrides.isRecomputingCounts}
      isCommittingPolicies={overrides.isCommittingPolicies}
      onConfirm={onConfirm}
      onPoliciesChange={onPoliciesChange}
      onClose={onClose}
    />
  );
  return { ...result, onConfirm, onPoliciesChange, onClose };
};

// The panel has several role="status" regions; pick the one carrying the text.
const statusWithText = (text: string) => {
  const match = screen.getAllByRole("status").find((element) => element.textContent?.includes(text));
  if (!match) throw new Error(`No role="status" region contains "${text}"`);
  return match;
};

afterEach(() => {
  cleanup();
});

describe("CsvImportPreviewPanel", () => {
  it("summarises the review as new, updated, unchanged and rejected rows from the preview", () => {
    renderPanel({ ...basePreview, validRowCount: 7, createdCount: 4, updatedCount: 1, unchangedCount: 2, invalidRowCount: 3 });

    const summary = screen.getByRole("group", { name: "Resumen de la revisión" });
    expect(within(summary).getByText("Registros nuevos (se añaden)").parentElement).toHaveTextContent("4");
    expect(within(summary).getByText("Actualizaciones (se modifican)").parentElement).toHaveTextContent("1");
    expect(within(summary).getByText("Sin cambios (se omiten)").parentElement).toHaveTextContent("2");
    expect(within(summary).getByText("Filas rechazadas (no se importan)").parentElement).toHaveTextContent("3");
  });

  it("marks the rejected card amber when valid rows remain and red when nothing can be imported", () => {
    const { rerender } = renderPanel({ ...basePreview, validRowCount: 7, invalidRowCount: 3 });
    const card = () => screen.getByText("Filas rechazadas (no se importan)").parentElement!;

    expect(card()).toHaveClass("bg-amber-50");

    rerender(
      <CsvImportPreviewPanel isImporting={false} isMutating={false} onConfirm={vi.fn()} onPoliciesChange={vi.fn()} onClose={vi.fn()}
        preview={{ ...basePreview, validRowCount: 0, invalidRowCount: 3 }} />
    );

    expect(card()).toHaveClass("bg-red-50");
  });

  it("gives the review summary the same busy state as the counts while they are recomputed", () => {
    renderPanel({ ...basePreview, validRowCount: 1, createdCount: 1 }, { isRecomputingCounts: true });

    const summary = screen.getByRole("group", { name: "Resumen de la revisión" });
    expect(summary).toHaveAttribute("aria-busy", "true");
    expect(within(summary).getByText("Registros nuevos (se añaden)").nextElementSibling).toHaveClass("opacity-60");
  });

  it("announces recomputed update and unchanged counts in one polite status region", () => {
    const props = {
      isImporting: false,
      isMutating: false,
      onConfirm: vi.fn(),
      onPoliciesChange: vi.fn(),
      onClose: vi.fn()
    };
    const { rerender } = render(
      <CsvImportPreviewPanel {...props} preview={{ ...basePreview, updatedCount: 2, unchangedCount: 0 }} />
    );
    const region = screen.getByText("2 actualizaciones, 0 registros sin cambios");
    expect(region).toHaveAttribute("role", "status");
    expect(region).toHaveAttribute("aria-live", "polite");
    expect(region).toHaveAttribute("aria-atomic", "true");

    rerender(
      <CsvImportPreviewPanel {...props} preview={{ ...basePreview, updatedCount: 1, unchangedCount: 1 }} />
    );

    expect(screen.getByText("1 actualización, 1 registro sin cambios")).toBe(region);
    expect(region.closest('[role="status"]:not(p)')).toBeNull();
  });

  it("keeps the unchanged notice mounted at zero and out of the live regions", () => {
    renderPanel({ ...basePreview, validRowCount: 1, conflictCount: 1, unchangedCount: 0 });

    const notice = screen.getByText("0 registros sin cambios");
    expect(notice.closest('[role="status"]')).toBeNull();
  });

  it("blocks confirmation at once and shows the recount hint only after a delay", () => {
    vi.useFakeTimers();
    try {
      renderPanel(
        { ...basePreview, validRowCount: 1, conflictCount: 0 },
        { isRecomputingCounts: true }
      );

      const confirm = screen.getByRole("button", { name: /Confirmar importación/ });
      expect(confirm).toBeDisabled();
      expect(screen.queryByText("Recalculando recuentos…", { selector: "p:not(.sr-only)" })).not.toBeInTheDocument();
      expect(screen.getByRole("group", { name: "Recuentos de importación" })).toHaveAttribute("aria-busy", "true");
      expect(screen.getByText("Recalculando recuentos…", { selector: ".sr-only" })).toHaveAttribute("role", "status");

      act(() => {
        vi.advanceTimersByTime(300);
      });

      expect(confirm).toHaveAccessibleDescription("Recalculando recuentos…");
    } finally {
      vi.useRealTimers();
    }
  });

  it("dims the stale numbers while recounting", () => {
    renderPanel(
      { ...basePreview, validRowCount: 1, createdCount: 3 },
      { isRecomputingCounts: true }
    );

    expect(screen.getByText("Altas").nextElementSibling).toHaveClass("opacity-60");
  });

  describe("counts error", () => {
    const failed = { message: "boom", retryable: true };

    it("explains the failure in the footer, announces it once and focuses the counts on retry", () => {
      const onRetryCounts = vi.fn();
      render(
        <CsvImportPreviewPanel
          preview={{ ...basePreview, validRowCount: 1 }}
          isImporting={false}
          isMutating={false}
          onConfirm={vi.fn()}
          onPoliciesChange={vi.fn()}
          onClose={vi.fn()}
          countsError={failed}
          onRetryCounts={onRetryCounts}
        />
      );

      const confirm = screen.getByRole("button", { name: /Confirmar importación/ });
      expect(confirm).toBeDisabled();
      expect(confirm).toHaveAccessibleDescription(
        "No se pudieron recalcular los recuentos. Pulsa «Reintentar» junto a los recuentos."
      );
      expect(screen.getByText("boom")).toBeInTheDocument();
      expect(screen.getAllByRole("status").filter((region) =>
        region.textContent === "No se pudieron recalcular los recuentos")).toHaveLength(1);

      fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));

      expect(screen.getByRole("group", { name: "Recuentos de importación" })).toHaveFocus();
      expect(onRetryCounts).toHaveBeenCalledTimes(1);
    });

    it("tells the operator to pick the file again when the import expired", () => {
      render(
        <CsvImportPreviewPanel
          preview={{ ...basePreview, validRowCount: 1 }}
          isImporting={false}
          isMutating={false}
          onConfirm={vi.fn()}
          onPoliciesChange={vi.fn()}
          onClose={vi.fn()}
          countsError={{ message: "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.", retryable: false }}
        />
      );

      expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toHaveAccessibleDescription(
        "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo."
      );
    });
  });

  it("drops the explanatory tail from the unchanged notice when nothing is unchanged", () => {
    renderPanel({ ...basePreview, validRowCount: 1, conflictCount: 1, unchangedCount: 0 });

    expect(screen.queryByText(/ya están actualizados/, { exact: false })).not.toBeInTheDocument();
  });

  it("says what is filled in, what is added and what is kept", () => {
    renderPanel({
      ...basePreview,
      fileName: "buscas.ods",
      parsedBeepersCellCount: 2,
      incomingBeeperRecordCount: 2,
      currentBeeperRecordCount: 3
    });

    expect(statusWithText("Se completarán")).toHaveTextContent(
      "Se completarán los datos que falten en los buscas guardados que estén en el archivo y se añadirán los nuevos; el archivo tiene 2 buscas. Los buscas importados anteriormente que no estén en el archivo se conservarán."
    );
  });

  it("distinguishes source cells from distinct buscas when repeats were combined", () => {
    renderPanel({
      ...basePreview,
      fileName: "buscas.ods",
      parsedBeepersCellCount: 231,
      incomingBeeperRecordCount: 130,
      currentBeeperRecordCount: 623
    });

    expect(statusWithText("Se completarán")).toHaveTextContent(
      "Se completarán los datos que falten en los buscas guardados que estén en el archivo y se añadirán los nuevos; el archivo tiene 130 buscas. El archivo tenía 231 números de busca; 101 estaban repetidos y se guardarán una sola vez. Los buscas importados anteriormente que no estén en el archivo se conservarán."
    );
  });

  describe("zero-row file", () => {
    it("renders the file name and empty-file notice", () => {
      renderPanel({
        ...basePreview,
        fileName: "vacio.csv",
        totalRowCount: 0,
        previewRows: []
      });

      expect(screen.getByRole("heading", { name: "vacio.csv" })).toBeInTheDocument();
      expect(screen.getByText("El archivo no contiene filas de datos.")).toBeInTheDocument();
    });

    it("shows zero in all summary stat cells", () => {
      renderPanel(basePreview);

      const zeroValues = screen.getAllByText("0");
      expect(zeroValues.length).toBeGreaterThanOrEqual(4);
    });

    it("disables confirm when there are no valid rows to import", () => {
      renderPanel(basePreview);
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });
  });

  describe("all-valid rows", () => {
    const allValidPreview: CsvImportPreview = {
      ...basePreview,
      fileName: "all-valid.csv",
      totalRowCount: 3,
      validRowCount: 3,
      invalidRowCount: 0,
      warningCount: 0,
      createdCount: 3,
      recordCount: 3,
      mergedRecordCount: 3,
      typeCounts: { service: 2, person: 1 },
      areaCounts: { "gestion-administracion": 2 },
      previewRows: [
        {
          rowNumber: 2,
          status: "accepted",
          displayName: "Admisión Central",
          type: "service",
          department: "Admisión",
          area: "gestion-administracion",
          phone1Number: "12345"
        },
        {
          rowNumber: 3,
          status: "accepted",
          displayName: "Mostrador",
          type: "service",
          department: "Recepción",
          area: "gestion-administracion",
          phone1Number: "67890"
        },
        {
          rowNumber: 4,
          status: "accepted",
          displayName: "Dr. García",
          type: "person",
          department: "Urgencias",
          email1: "garcia@hospital.com"
        }
      ]
    };

    it("renders a table row for each accepted record", () => {
      renderPanel(allValidPreview);

      expect(screen.getByRole("table", { name: "Filas de importación" })).toBeInTheDocument();
      expect(screen.getByText("Admisión Central")).toBeInTheDocument();
      expect(screen.getByText("Mostrador")).toBeInTheDocument();
      expect(screen.getByText("Dr. García")).toBeInTheDocument();
    });

    it("shows accepted status badge for all rows", () => {
      renderPanel(allValidPreview);

      const badges = screen.getAllByText("Aceptada");
      expect(badges).toHaveLength(3);
    });

    it("shows phone and email fields in the table", () => {
      renderPanel(allValidPreview);

      expect(screen.getByText("12345")).toBeInTheDocument();
      expect(screen.getByText("67890")).toBeInTheDocument();
      expect(screen.getByText("garcia@hospital.com")).toBeInTheDocument();
    });

    it("shows type and area counts", () => {
      renderPanel(allValidPreview);

      // "Tipos detectados" chips show the Spanish
      // RECORD_TYPE_LABELS mapping, not the raw internal enum value. The
      // stored/internal typeCounts keys (service/person) are unchanged —
      // only the rendered label is translated.
      expect(screen.getByText("Servicio: 2")).toBeInTheDocument();
      expect(screen.getByText("Persona: 1")).toBeInTheDocument();
      expect(screen.getByText("gestion-administracion: 2")).toBeInTheDocument();
    });

    it("enables the confirm button", () => {
      renderPanel(allValidPreview);

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });

    it("calls onConfirm when confirm is clicked", () => {
      const { onConfirm } = renderPanel(allValidPreview);

      fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
      expect(onConfirm).toHaveBeenCalledTimes(1);
    });

    it("calls onClose when close is clicked", () => {
      const { onClose } = renderPanel(allValidPreview);

      fireEvent.click(screen.getByRole("button", { name: "Cerrar vista previa" }));
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it("does not render a blocker alert", () => {
      renderPanel(allValidPreview);

      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
  });

  describe("mixed valid and invalid rows", () => {
    const mixedPreview: CsvImportPreview = {
      ...basePreview,
      fileName: "mixed.csv",
      totalRowCount: 3,
      validRowCount: 1,
      invalidRowCount: 2,
      warningCount: 0,
      createdCount: 0,
      updatedCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      rowIssues: [
        {
          rowNumber: 3,
          displayName: "Fila sin tipo",
          messages: ["El tipo es obligatorio."]
        },
        {
          rowNumber: 4,
          displayName: undefined,
          messages: ["El nombre visible es obligatorio.", "Cada fila necesita al menos un teléfono, un correo o un dato de ubicación."]
        }
      ],
      previewRows: [
        {
          rowNumber: 2,
          status: "accepted",
          displayName: "Registro Válido",
          type: "service",
          phone1Number: "11111"
        },
        {
          rowNumber: 3,
          status: "rejected",
          displayName: "Fila sin tipo",
          errorMessages: ["El tipo es obligatorio."]
        },
        {
          rowNumber: 4,
          status: "rejected",
          errorMessages: [
            "El nombre visible es obligatorio.",
            "Cada fila necesita al menos un teléfono, un correo o un dato de ubicación."
          ]
        }
      ]
    };

    it("renders an informational (non-blocking) notice about rejected rows", () => {
      renderPanel(mixedPreview);

      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      const status = statusWithText("2 filas rechazadas");
      expect(status).toBeInTheDocument();
    });

    it("enables the confirm button when at least one row is valid, even with rejected rows present", () => {
      renderPanel(mixedPreview);

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });

    it("calls onConfirm for a partial import when confirm is clicked", () => {
      const { onConfirm } = renderPanel(mixedPreview);

      fireEvent.click(screen.getByRole("button", { name: /Confirmar importación/ }));
      expect(onConfirm).toHaveBeenCalledTimes(1);
    });

    it("shows rejected status badge for invalid rows", () => {
      renderPanel(mixedPreview);

      const rejectedBadges = screen.getAllByText("Rechazada");
      expect(rejectedBadges).toHaveLength(2);
    });

    it("shows accepted badge for the valid row", () => {
      renderPanel(mixedPreview);

      expect(screen.getByText("Aceptada")).toBeInTheDocument();
    });

    it("renders error messages inline in the row table", () => {
      renderPanel(mixedPreview);

      expect(screen.getByText("El tipo es obligatorio.")).toBeInTheDocument();
      expect(screen.getByText("El nombre visible es obligatorio.")).toBeInTheDocument();
      expect(screen.getByText("Cada fila necesita al menos un teléfono, un correo o un dato de ubicación.")).toBeInTheDocument();
    });

    it("shows 'Sin nombre' placeholder for rows without a displayName", () => {
      renderPanel(mixedPreview);

      expect(screen.getByText("Sin nombre")).toBeInTheDocument();
    });
  });

  describe("all-rejected rows", () => {
    const allRejectedPreview: CsvImportPreview = {
      ...basePreview,
      fileName: "broken.csv",
      totalRowCount: 2,
      validRowCount: 0,
      invalidRowCount: 2,
      rowIssues: [
        {
          rowNumber: 2,
          messages: ["El tipo es obligatorio.", "El nombre visible es obligatorio."]
        },
        {
          rowNumber: 3,
          messages: ["El tipo es obligatorio."]
        }
      ],
      previewRows: [
        {
          rowNumber: 2,
          status: "rejected",
          errorMessages: ["El tipo es obligatorio.", "El nombre visible es obligatorio."]
        },
        {
          rowNumber: 3,
          status: "rejected",
          errorMessages: ["El tipo es obligatorio."]
        }
      ]
    };

    it("blocks import with a clear message", () => {
      renderPanel(allRejectedPreview);

      const alert = screen.getByRole("alert");
      expect(alert).toHaveTextContent("2 filas con errores");
    });

    it("disables the confirm button", () => {
      renderPanel(allRejectedPreview);

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });

    it("renders two rejected badges", () => {
      renderPanel(allRejectedPreview);

      expect(screen.getAllByText("Rechazada")).toHaveLength(2);
    });

    it("does not render any accepted or warning badges", () => {
      renderPanel(allRejectedPreview);

      expect(screen.queryByText("Aceptada")).not.toBeInTheDocument();
      expect(screen.queryByText("Advertencia")).not.toBeInTheDocument();
    });
  });

  describe("rows with warnings only", () => {
    const warningOnlyPreview: CsvImportPreview = {
      ...basePreview,
      fileName: "warnings.csv",
      totalRowCount: 2,
      validRowCount: 2,
      invalidRowCount: 0,
      warningCount: 2,
      createdCount: 2,
      recordCount: 2,
      mergedRecordCount: 2,
      warnings: [
        {
          rowNumber: 2,
          displayName: "Urgencias",
          message: "El área \"urgencias\" no está soportada y se omitirá."
        },
        {
          rowNumber: 3,
          displayName: "Rayos",
          message: "El tipo de teléfono \"ext\" no está soportado y se normalizó como \"other\"."
        }
      ],
      previewRows: [
        {
          rowNumber: 2,
          status: "warning",
          displayName: "Urgencias",
          type: "service",
          phone1Number: "55555",
          warningMessages: ["El área \"urgencias\" no está soportada y se omitirá."]
        },
        {
          rowNumber: 3,
          status: "warning",
          displayName: "Rayos",
          type: "service",
          phone1Number: "44444",
          warningMessages: ["El tipo de teléfono \"ext\" no está soportado y se normalizó como \"other\"."]
        }
      ]
    };

    it("renders warning status badges for both rows", () => {
      renderPanel(warningOnlyPreview);

      const warningBadges = screen.getAllByText("Advertencia");
      expect(warningBadges).toHaveLength(2);
    });

    it("renders an informational warning acknowledgement (not an alert)", () => {
      renderPanel(warningOnlyPreview);

      const status = statusWithText("2 advertencias detectadas");
      expect(status).toBeInTheDocument();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });

    it("enables the confirm button since no rows are blocked", () => {
      renderPanel(warningOnlyPreview);

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });

    it("shows warning messages inline in the row table", () => {
      renderPanel(warningOnlyPreview);

      expect(screen.getByText("El área \"urgencias\" no está soportada y se omitirá.")).toBeInTheDocument();
      expect(screen.getByText("El tipo de teléfono \"ext\" no está soportado y se normalizó como \"other\".")).toBeInTheDocument();
    });
  });

  describe("conflict policies", () => {
    const conflictPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "conflicts.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "import-1",
            displayName: "Mostrador importado",
            department: "Admisión",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: "existing-1",
            displayName: "Mostrador actual",
            department: "Admisión",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    };

    it("tells the operator every conflict is combined by default and allows confirming", () => {
      renderPanel({
        ...conflictPreview,
        conflictedRecords: conflictPreview.conflictedRecords.map((conflict) => ({ ...conflict, selectedPolicy: "merge-fields" as const }))
      });

      expect(statusWithText("Todas se combinarán por defecto")).toHaveTextContent("cambia cualquiera antes de confirmar");
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeEnabled();
    });

    it("calls onPoliciesChange when a policy is selected", () => {
      const { onPoliciesChange } = renderPanel(conflictPreview);

      fireEvent.click(screen.getByRole("radio", { name: "Combinar" }));

      expect(onPoliciesChange).toHaveBeenCalledWith([0], "merge-fields");
    });

    it("keeps confirmation enabled after a conflict is changed from the default", () => {
      renderPanel({
        ...conflictPreview,
        conflictedRecords: [
          {
            ...conflictPreview.conflictedRecords[0]!,
            selectedPolicy: "overwrite"
          }
        ]
      });

      expect(statusWithText("Todas se combinarán por defecto")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });
  });

  // Regression (PR #152 review): a conflict whose ONLY meaningful difference
  // is a customFields value looks, in the visible diff card, like an
  // identical pair — the operator has no visible evidence of why it was
  // flagged. `customFieldsOnlyDiff` must surface a notice explaining this.
  describe("customFields-only conflict notice", () => {
    const customFieldsOnlyConflictPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "conflicts.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "import-1",
            displayName: "Mostrador Central",
            department: "Admisión",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: "existing-1",
            displayName: "Mostrador Central",
            department: "Admisión",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id",
          customFieldsOnlyDiff: true
        }
      ]
    };

    it("shows a notice explaining the hidden customFields difference", () => {
      renderPanel(customFieldsOnlyConflictPreview);

      expect(
        screen.getByText(/la diferencia está en un campo personalizado/i)
      ).toBeInTheDocument();
    });

    it("names the fields that differ in one line on the conflict card", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          {
            ...customFieldsOnlyConflictPreview.conflictedRecords[0]!,
            customFieldsOnlyDiff: false,
            differingFields: ["department", "notes", "phoneKind"]
          }
        ]
      });

      expect(
        screen.getByText(/^Distinto en: departamento, notas, tipo de teléfono\.$/)
      ).toBeInTheDocument();
    });

    it("names every field the backend can report in Spanish and never shows a raw key", () => {
      // Pinned by the Rust test kept_differences_names_exactly_the_fields_the_renderer_labels.
      const rustKeys = ["displayName", "notes", "department", "service", "area", "specialty", "role", "schedule", "center", "building", "floor", "room", "locationText", "sector", "section", "customFields", "phoneKind"];
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          { ...customFieldsOnlyConflictPreview.conflictedRecords[0]!, customFieldsOnlyDiff: false, differingFields: rustKeys }
        ]
      });

      const line = screen.getByText(/^Distinto en:/).textContent ?? "";
      const labels = line.replace(/^Distinto en: /, "").replace(/\.$/, "").split(", ");
      expect(labels).toHaveLength(rustKeys.length);
      expect(new Set(labels).size).toBe(rustKeys.length);
      for (const key of rustKeys) {
        // "sector" is the same word in Spanish; every other key must not leak.
        if (key !== "sector") expect(line).not.toContain(key);
      }
    });

    it("writes the room label without a doubled period", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          { ...customFieldsOnlyConflictPreview.conflictedRecords[0]!, customFieldsOnlyDiff: false, differingFields: ["room"] }
        ]
      });

      expect(screen.getByText("Distinto en: habitación.")).toBeInTheDocument();
    });

    it("leaves a custom-field-only difference to its own note", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          { ...customFieldsOnlyConflictPreview.conflictedRecords[0]!, customFieldsOnlyDiff: true, differingFields: ["customFields"] }
        ]
      });

      expect(screen.queryByText(/Distinto en:/)).not.toBeInTheDocument();
      expect(screen.getByText(/la diferencia está en un campo personalizado/i)).toBeInTheDocument();
    });

    it("shows the differing-fields line whatever policy the card has", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          { ...customFieldsOnlyConflictPreview.conflictedRecords[0]!, customFieldsOnlyDiff: false, differingFields: ["notes"], selectedPolicy: "overwrite" }
        ]
      });

      expect(screen.getByText("Distinto en: notas.")).toBeInTheDocument();
    });

    it("shows no differing-fields line when nothing differs", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          {
            ...customFieldsOnlyConflictPreview.conflictedRecords[0]!,
            customFieldsOnlyDiff: false,
            differingFields: []
          }
        ]
      });

      expect(screen.queryByText(/Distinto en:/)).not.toBeInTheDocument();
    });

    it("keeps Cerrar disabled while the policies are committing but not while only the counts recompute", () => {
      const committing = renderPanel(basePreview, { isCommittingPolicies: true });
      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeDisabled();
      committing.unmount();

      renderPanel(basePreview, { isRecomputingCounts: true });
      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeEnabled();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });

    it("tells that Combinar also adds buscas", () => {
      renderPanel(customFieldsOnlyConflictPreview);

      expect(screen.getByText(/teléfonos, correos, etiquetas y campos personalizados se añaden; de los buscas se añaden los que falten y se conservan los guardados/i)).toBeInTheDocument();
    });

    it("does not show the notice for a regular conflict without customFieldsOnlyDiff", () => {
      renderPanel({
        ...customFieldsOnlyConflictPreview,
        conflictedRecords: [
          {
            ...customFieldsOnlyConflictPreview.conflictedRecords[0]!,
            customFieldsOnlyDiff: false
          }
        ]
      });

      expect(
        screen.queryByText(/la diferencia está en un campo personalizado/i)
      ).not.toBeInTheDocument();
    });
  });

  // ---------------------------------------------------------------------------
  // Field-level diff display in conflict cards
  // ---------------------------------------------------------------------------
  describe("conflict field-level diff", () => {
    const phoneConflictPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "phone-conflict.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "import-ph-1",
            displayName: "Urgencias Importada",
            department: "Urgencias",
            service: "Triaje",
            specialty: "Triage avanzado",
            locationSummary: "Edificio A · Planta 1",
            phones: [
              { number: "12345", kind: "direct" },
              { number: "99999", kind: "fax", label: "Fax" }
            ],
            emails: [{ address: "urgencias@hospital.com", label: "Principal" }],
            socials: [{ platform: "instagram", handle: "urgencias_h" }]
          },
          matchingRecord: {
            beepers: [],
            id: "existing-ph-1",
            displayName: "Urgencias Actual",
            department: "Urgencias",
            service: "Triaje",
            phones: [
              { number: "12345", kind: "direct" },
              { number: "11111", kind: "other" }
            ],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "phone-match",
          conflictReasonKey: "conflict_reason.phone_match",
          matchingFieldValue: "12345"
        }
      ]
    };

    it("shows the match signal with the matching phone number in the reason label", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText(/Teléfono coincidente: 12345/)).toBeInTheDocument();
    });

    it("renders both record columns with Entrante and Existente labels", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText("Entrante")).toBeInTheDocument();
      expect(screen.getByText("Existente")).toBeInTheDocument();
    });

    it("renders display names for both sides of the conflict", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText("Urgencias Importada")).toBeInTheDocument();
      expect(screen.getByText("Urgencias Actual")).toBeInTheDocument();
    });

    it("highlights the matching phone number on both sides", () => {
      renderPanel(phoneConflictPreview);

      // Both columns show the matching phone with highlighted styling
      const highlightedPhones = screen.getAllByText(/^12345$/);
      expect(highlightedPhones.length).toBeGreaterThanOrEqual(2);
      for (const el of highlightedPhones) {
        expect(el.closest("li")).toHaveClass("bg-amber-100");
      }
    });

    it("renders non-matching phones without highlight", () => {
      renderPanel(phoneConflictPreview);

      const faxPhoneEl = screen.getByText("99999");
      expect(faxPhoneEl.closest("li")).not.toHaveClass("bg-amber-100");
    });

    it("renders email addresses in both columns", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText("urgencias@hospital.com")).toBeInTheDocument();
    });

    it("renders social handles", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText("@urgencias_h")).toBeInTheDocument();
    });

    it("renders specialty and location summary when present", () => {
      renderPanel(phoneConflictPreview);

      expect(screen.getByText(/Triage avanzado/)).toBeInTheDocument();
      expect(screen.getByText("Edificio A · Planta 1")).toBeInTheDocument();
    });

    it("renders a 'Sin teléfonos ni correos' placeholder when a record has none", () => {
      renderPanel({
        ...phoneConflictPreview,
        conflictedRecords: [
          {
            ...phoneConflictPreview.conflictedRecords[0]!,
            importedRecord: {
              ...phoneConflictPreview.conflictedRecords[0]!.importedRecord,
              phones: [],
              emails: [],
              socials: []
            }
          }
        ]
      });

      expect(screen.getByText("Sin teléfonos ni correos")).toBeInTheDocument();
    });

    it("does NOT show 'Sin teléfonos ni correos' when the record has socials but no phones or emails (Bug-3)", () => {
      // Regression guard for Bug-3: a record with socials only was showing
      // both the social list AND the empty-state note simultaneously.  The note must
      // only appear when phones, emails AND socials are all empty.
      renderPanel({
        ...phoneConflictPreview,
        conflictedRecords: [
          {
            ...phoneConflictPreview.conflictedRecords[0]!,
            importedRecord: {
              ...phoneConflictPreview.conflictedRecords[0]!.importedRecord,
              phones: [],
              emails: [],
              socials: [{ platform: "instagram", handle: "urgencias_h" }]
            }
          }
        ]
      });

      // The social handle must be visible
      expect(screen.getByText("@urgencias_h")).toBeInTheDocument();
      // The contradictory empty-state note must NOT appear
      expect(screen.queryByText("Sin teléfonos ni correos")).not.toBeInTheDocument();
    });

    it("shows only the reason label (no colon+value) when matchingFieldValue is absent", () => {
      renderPanel({
        ...phoneConflictPreview,
        conflictedRecords: [
          {
            ...phoneConflictPreview.conflictedRecords[0]!,
            matchingFieldValue: undefined
          }
        ]
      });

      expect(screen.getByText("Teléfono coincidente")).toBeInTheDocument();
      expect(screen.queryByText(/Teléfono coincidente:/)).not.toBeInTheDocument();
    });

    it("labels a name-service-match conflict as the same name and service, with no matching value", () => {
      renderPanel({
        ...basePreview,
        fileName: "name-service-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: { beepers: [], id: "import-ns-1", displayName: "Secretaría", phones: [{ number: "302", kind: "other" }], emails: [], socials: [] },
            matchingRecord: { beepers: [], id: "existing-ns-1", displayName: "Secretaría", phones: [{ number: "301", kind: "other" }], emails: [], socials: [] },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "name-service-match",
            conflictReasonKey: "conflict_reason.name_service"
          }
        ]
      });

      expect(screen.getByText("Mismo nombre y servicio")).toBeInTheDocument();
    });

    it("labels an external-id conflict between two rows of the file as repeated in the file", () => {
      renderPanel({
        ...basePreview,
        fileName: "in-file-id-conflict.csv",
        totalRowCount: 2,
        validRowCount: 2,
        recordCount: 2,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 1,
            importedRecord: { beepers: [], id: "import-id-2", displayName: "Ana", phones: [{ number: "222", kind: "other" }], emails: [], socials: [] },
            matchingRecord: { beepers: [], id: "import-id-1", displayName: "Ana", phones: [{ number: "111", kind: "other" }], emails: [], socials: [] },
            matchingRecordIndex: 0,
            matchingRecordSource: "import",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id_in_file"
          }
        ]
      });

      expect(screen.getByText("Repetido en el archivo (mismo código)")).toBeInTheDocument();
      expect(screen.queryByText("Este contacto ya existe en la agenda (mismo código)")).not.toBeInTheDocument();
    });

    it("renders email-match conflict with highlighted email on both sides", () => {
      renderPanel({
        ...basePreview,
        fileName: "email-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-em-1",
              displayName: "Dr. García Importado",
              phones: [],
              emails: [{ address: "garcia@hospital.com" }],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-em-1",
              displayName: "Dr. García",
              phones: [],
              emails: [{ address: "garcia@hospital.com", label: "Corporativo" }],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "email-match",
            conflictReasonKey: "conflict_reason.email_match",
            matchingFieldValue: "garcia@hospital.com"
          }
        ]
      });

      expect(screen.getByText(/Correo coincidente: garcia@hospital.com/)).toBeInTheDocument();
      const emailEls = screen.getAllByText("garcia@hospital.com");
      expect(emailEls.length).toBeGreaterThanOrEqual(2);
      for (const el of emailEls) {
        expect(el.closest("li")).toHaveClass("bg-amber-100");
      }
    });

    // BUG-1: formatted numbers must highlight via normalized intersection
    it("highlights a matching phone when the two sides have different formatting", () => {
      // existing: "555 12 34" (formatted), incoming: "5551234" (digits-only)
      // Both normalize to "5551234" → both must be highlighted.
      renderPanel({
        ...basePreview,
        fileName: "formatted-phone-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-fmt-1",
              displayName: "Servicio Importado",
              phones: [
                { number: "5551234", kind: "direct" },
                { number: "9999999", kind: "other" }
              ],
              emails: [],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-fmt-1",
              displayName: "Servicio Existente",
              phones: [
                { number: "555 12 34", kind: "direct" },
                { number: "8888888", kind: "fax" }
              ],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "phone-match",
            conflictReasonKey: "conflict_reason.phone_match",
            matchingFieldValue: "5551234"
          }
        ]
      });

      // The two matching numbers have different raw strings but same normalized form
      const importedMatch = screen.getByText("5551234");
      const existingMatch = screen.getByText("555 12 34");
      expect(importedMatch.closest("li")).toHaveClass("bg-amber-100");
      expect(existingMatch.closest("li")).toHaveClass("bg-amber-100");

      // Non-shared phones must NOT be highlighted
      expect(screen.getByText("9999999").closest("li")).not.toHaveClass("bg-amber-100");
      expect(screen.getByText("8888888").closest("li")).not.toHaveClass("bg-amber-100");
    });

    // BUG-1: email intersection must handle different cases
    it("highlights a matching email when the two sides have different case", () => {
      renderPanel({
        ...basePreview,
        fileName: "case-email-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-case-em-1",
              displayName: "Dr. López Importado",
              phones: [],
              emails: [
                { address: "Lopez@Hospital.com" },
                { address: "other@hospital.com" }
              ],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-case-em-1",
              displayName: "Dr. López",
              phones: [],
              emails: [
                { address: "lopez@hospital.com" },
                { address: "unrelated@other.com" }
              ],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "email-match",
            conflictReasonKey: "conflict_reason.email_match",
            matchingFieldValue: "lopez@hospital.com"
          }
        ]
      });

      // Both case variants of the shared email must be highlighted
      expect(screen.getByText("Lopez@Hospital.com").closest("li")).toHaveClass("bg-amber-100");
      expect(screen.getByText("lopez@hospital.com").closest("li")).toHaveClass("bg-amber-100");

      // Non-shared emails must NOT be highlighted
      expect(screen.getByText("other@hospital.com").closest("li")).not.toHaveClass("bg-amber-100");
      expect(screen.getByText("unrelated@other.com").closest("li")).not.toHaveClass("bg-amber-100");
    });

    // Content-composed keys like `${phone.number}|${label}` collide when
    // two contact methods share the same value, causing a React duplicate-key warning and
    // risking the highlight state being applied to the wrong row on reconciliation.
    it("renders duplicate phone entries with identical number and label without a React key collision, keeping the correct highlight on every row", () => {
      const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});

      renderPanel({
        ...basePreview,
        fileName: "duplicate-phone-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-dup-1",
              displayName: "Servicio Duplicado",
              // Two entries with the exact same number AND label — the pre-fix key
              // `${phone.number}|${label ?? ""}` would collide for both rows.
              phones: [
                { number: "12345", kind: "direct" },
                { number: "12345", kind: "direct" }
              ],
              emails: [],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-dup-1",
              displayName: "Servicio Duplicado Existente",
              phones: [{ number: "12345", kind: "direct" }],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "phone-match",
            conflictReasonKey: "conflict_reason.phone_match",
            matchingFieldValue: "12345"
          }
        ]
      });

      // Both duplicate rows in the imported column plus the one in the existing column
      // must all be rendered and highlighted — a key collision must not cause React to
      // silently drop, merge, or misattribute the highlight of one of the duplicate rows.
      const matchingPhones = screen.getAllByText("12345");
      expect(matchingPhones).toHaveLength(3);
      for (const el of matchingPhones) {
        expect(el.closest("li")).toHaveClass("bg-amber-100");
      }

      // React must not warn about two children sharing the same key.
      const hasDuplicateKeyWarning = consoleErrorSpy.mock.calls.some((call) =>
        call.some((arg) => typeof arg === "string" && /same key|unique "key" prop/i.test(arg))
      );
      expect(hasDuplicateKeyWarning).toBe(false);

      consoleErrorSpy.mockRestore();
    });
  });

  // ---------------------------------------------------------------------------
  // BUG-2: missing arrays on conflict record must not crash the panel
  // ---------------------------------------------------------------------------
  describe("conflict record robustness — missing arrays (BUG-2)", () => {
    it("renders without crashing when phones/emails/socials are absent on both records", () => {
      // Simulate a stale/untyped IPC payload that omits the array fields.
      const incompleteRecord = {
        id: "incomplete-1",
        type: "service",
        displayName: "Servicio Sin Arrays",
        status: "active"
      } as unknown as ConflictRecordSummary;

      renderPanel({
        ...basePreview,
        fileName: "incomplete-conflict.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: incompleteRecord,
            matchingRecord: incompleteRecord,
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "phone-match",
            conflictReasonKey: "conflict_reason.phone_match",
            matchingFieldValue: undefined
          }
        ]
      });

      // Should render the empty-state placeholder, not throw
      const emptyStates = screen.getAllByText("Sin teléfonos ni correos");
      expect(emptyStates.length).toBeGreaterThanOrEqual(1);
    });
  });

  // ---------------------------------------------------------------------------
  // BUG-3: specialty separator must not appear when service is absent
  // ---------------------------------------------------------------------------
  describe("specialty org field separator (BUG-3)", () => {
    const makeSpecialtyConflict = (overrides: Partial<{ department?: string; service?: string; specialty?: string }>) => ({
      ...basePreview,
      fileName: "specialty-conflict.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "spec-import-1",
            displayName: "Servicio",
            phones: [],
            emails: [],
            socials: [],
            ...overrides
          },
          matchingRecord: {
            beepers: [],
            id: "spec-existing-1",
            displayName: "Servicio Existente",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing" as const,
          conflictType: "external-id-match" as const,
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    });

    it("does not render a dangling bullet when specialty is the only org field present", () => {
      // No department, no service — specialty alone must not get a leading " · "
      renderPanel(makeSpecialtyConflict({ specialty: "TAC" }));

      expect(screen.getAllByText(/TAC/)[0]).toBeInTheDocument();
      // The span for specialty must NOT start with a bullet separator
      const specialtySpans = document.querySelectorAll(".text-slate-500 span");
      const tacSpan = Array.from(specialtySpans).find((el) => el.textContent?.includes("TAC"));
      expect(tacSpan?.textContent?.trimStart()).toBe("TAC");
    });

    it("renders separator before specialty when department is present", () => {
      renderPanel(makeSpecialtyConflict({ department: "Radiología", specialty: "TAC" }));

      // The full org line should read "Radiología · TAC"
      expect(screen.getAllByText(/Radiología/)[0]).toBeInTheDocument();
      const orgDivs = document.querySelectorAll(".text-slate-500");
      const combined = Array.from(orgDivs).map((el) => el.textContent).join(" ");
      expect(combined).toMatch(/Radiología.*·.*TAC/);
    });

    it("renders separator before specialty when service is present", () => {
      renderPanel(makeSpecialtyConflict({ service: "Urgencias", specialty: "Triaje" }));

      const orgDivs = document.querySelectorAll(".text-slate-500");
      const combined = Array.from(orgDivs).map((el) => el.textContent).join(" ");
      expect(combined).toMatch(/Urgencias.*·.*Triaje/);
    });
  });

  describe("detected format display", () => {
    it("shows detected format without a redundant confidence label", () => {
      renderPanel({
        ...basePreview,
        detectedFormat: "plantilla normalizada",
        detectionConfidence: "high"
      });

      expect(screen.getByText(/plantilla normalizada/)).toBeInTheDocument();
      expect(screen.queryByText(/confianza/)).not.toBeInTheDocument();
    });

    it("shows medium confidence in a single warning", () => {
      renderPanel({
        ...basePreview,
        detectedFormat: "exportación cruda de servicios",
        detectionConfidence: "medium"
      });

      expect(screen.getAllByText(/confianza media/i)).toHaveLength(1);
    });

    it("does not render format line when detectedFormat is absent", () => {
      renderPanel(basePreview);

      expect(screen.queryByText(/Tipo de archivo:/)).not.toBeInTheDocument();
    });

    it("shows the format line without a confidence label when detectionConfidence is undefined", () => {
      renderPanel({
        ...basePreview,
        detectedFormat: "plantilla normalizada",
        detectionConfidence: undefined
      });

      expect(screen.getByText("Formato detectado: plantilla normalizada")).toBeInTheDocument();
      expect(screen.queryByText(/confianza/)).not.toBeInTheDocument();
    });
  });

  describe("interaction states", () => {
    it("disables both buttons while isMutating is true", () => {
      renderPanel(basePreview, { isMutating: true });

      expect(screen.getByRole("button", { name: "Cerrar vista previa" })).toBeDisabled();
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });

    it("shows importing label on confirm button while isImporting", () => {
      renderPanel(basePreview, { isImporting: true, isMutating: true });

      expect(screen.getByRole("button", { name: "Importando…" })).toBeInTheDocument();
    });
  });

  describe("singular vs plural blocker message", () => {
    it("uses singular 'fila rechazada' when exactly one row is rejected", () => {
      renderPanel({
        ...basePreview,
        invalidRowCount: 1,
        rowIssues: [{ rowNumber: 2, messages: ["El tipo es obligatorio."] }],
        previewRows: [
          { rowNumber: 2, status: "rejected", errorMessages: ["El tipo es obligatorio."] }
        ]
      });

      expect(screen.getByRole("alert")).toHaveTextContent("1 fila con errores");
    });
  });

  describe("deferred-skip informational notes", () => {
    it("shows the beepers note when beepersSkippedRowCount > 0 (empty/comment beepers rows)", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 3,
        beepersSkippedRowCount: 5,
        previewRows: []
      });

      const notes = screen.getAllByRole("note");
      expect(notes).toHaveLength(1);
      expect(notes[0]).toHaveTextContent("5 filas de buscas sin número");
      expect(notes[0]).toHaveTextContent("hojas de buscas");
    });

    it("shows the social note when socialHandleSkippedRowCount > 0", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 3,
        socialHandleSkippedRowCount: 2,
        previewRows: []
      });

      const notes = screen.getAllByRole("note");
      expect(notes).toHaveLength(1);
      expect(notes[0]).toHaveTextContent("2 filas omitidas");
      expect(notes[0]).toHaveTextContent("redes sociales");
    });

    it("shows both notes when beepersSkippedRowCount and socialHandleSkippedRowCount are both > 0", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 3,
        beepersSkippedRowCount: 3,
        socialHandleSkippedRowCount: 1,
        previewRows: []
      });

      const notes = screen.getAllByRole("note");
      expect(notes).toHaveLength(2);
    });

    it("uses singular 'fila de buscas sin número' when exactly one beepers row is skipped", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 1,
        beepersSkippedRowCount: 1,
        previewRows: []
      });

      const notes = screen.getAllByRole("note");
      expect(notes[0]).toHaveTextContent("1 fila de buscas sin número");
    });

    it("uses singular 'fila omitida' when exactly one social-handle row is skipped", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 1,
        socialHandleSkippedRowCount: 1,
        previewRows: []
      });

      const notes = screen.getAllByRole("note");
      expect(notes[0]).toHaveTextContent("1 fila omitida");
      expect(notes[0]).toHaveTextContent("redes sociales");
    });

    it("does not render any note when both counts are 0", () => {
      renderPanel({ ...basePreview, beepersSkippedRowCount: 0, socialHandleSkippedRowCount: 0 });

      expect(screen.queryByRole("note")).not.toBeInTheDocument();
    });

    it("does not disable the confirm button when skip counts are > 0", () => {
      renderPanel({
        ...basePreview,
        validRowCount: 2,
        beepersSkippedRowCount: 3,
        previewRows: []
      });

      // Skip counts alone do not block import.
      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });
  });

  describe("beepers-only workbook confirm gate", () => {
    it("enables the confirm button when parsedBeepersCellCount > 0 and validRowCount === 0", () => {
      // A beepers-only ODS: no contact rows but valid beepers content was parsed.
      renderPanel({
        ...basePreview,
        validRowCount: 0,
        parsedBeepersCellCount: 12,
        previewRows: []
      });

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });

    it("keeps the confirm button disabled when both validRowCount and parsedBeepersCellCount are 0", () => {
      // A truly empty workbook: nothing to import at all.
      renderPanel({
        ...basePreview,
        validRowCount: 0,
        parsedBeepersCellCount: 0,
        previewRows: []
      });

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).toBeDisabled();
    });
  });

  // ---------------------------------------------------------------------------
  // Multi-select and bulk-apply conflict resolution
  // ---------------------------------------------------------------------------
  describe("conflict multi-select and bulk-apply", () => {
    /** Two-conflict preview — provides the surface needed for all multi-select tests. */
    const twoConflictPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "multi-conflict.csv",
      totalRowCount: 2,
      validRowCount: 2,
      recordCount: 2,
      mergedRecordCount: 2,
      updatedCount: 2,
      conflictCount: 2,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            id: "import-mc-0",
            type: "service",
            displayName: "Servicio A importado",
            status: "active",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            id: "existing-mc-0",
            type: "service",
            displayName: "Servicio A actual",
            status: "active",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        },
        {
          recordIndex: 1,
          importedRecord: {
            id: "import-mc-1",
            type: "service",
            displayName: "Servicio B importado",
            status: "active",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            id: "existing-mc-1",
            type: "service",
            displayName: "Servicio B actual",
            status: "active",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 1,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    };

    // --- checkbox presence ---

    it("renders a per-conflict checkbox for each conflict card", () => {
      renderPanel(twoConflictPreview);

      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ })).toBeInTheDocument();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio B importado/ })).toBeInTheDocument();
    });

    it("renders a select-all checkbox in the bulk toolbar", () => {
      renderPanel(twoConflictPreview);

      expect(screen.getByRole("checkbox", { name: /Seleccionar todos/ })).toBeInTheDocument();
    });

    // Regression: two imported rows with an identical displayName must still get
    // distinct accessible names for their per-conflict checkbox (the recordIndex
    // disambiguator was dropped in a prior change, causing duplicate aria-labels).
    it("keeps per-conflict checkbox aria-labels unique when displayName repeats across conflicts", () => {
      const duplicateNamePreview = {
        ...twoConflictPreview,
        conflictedRecords: twoConflictPreview.conflictedRecords.map((conflict) => ({
          ...conflict,
          importedRecord: { ...conflict.importedRecord, displayName: "Servicio Repetido" }
        }))
      };

      renderPanel(duplicateNamePreview);

      const first = screen.getByRole("checkbox", { name: "Seleccionar Servicio Repetido (conflicto 1)" });
      const second = screen.getByRole("checkbox", { name: "Seleccionar Servicio Repetido (conflicto 2)" });

      expect(first).toBeInTheDocument();
      expect(second).toBeInTheDocument();
      expect(first).not.toBe(second);
    });

    // --- select-all / deselect-all ---

    it("select-all checks all per-conflict checkboxes", () => {
      renderPanel(twoConflictPreview);

      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar todos/ }));

      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ })).toBeChecked();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio B importado/ })).toBeChecked();
    });

    it("clicking select-all when all are selected deselects all", () => {
      renderPanel(twoConflictPreview);

      // Select all then deselect all
      const selectAllCb = screen.getByRole("checkbox", { name: /Seleccionar todos/ });
      fireEvent.click(selectAllCb); // select all
      fireEvent.click(selectAllCb); // now label says "Deseleccionar todos" — same element

      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ })).not.toBeChecked();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio B importado/ })).not.toBeChecked();
    });

    it("selecting one conflict individually makes it checked", () => {
      renderPanel(twoConflictPreview);

      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ }));

      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ })).toBeChecked();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio B importado/ })).not.toBeChecked();
    });

    // --- bulk-apply to selected ---

    it("shows bulk-apply controls only when at least one conflict is selected", () => {
      renderPanel(twoConflictPreview);

      // Initially hidden
      expect(screen.queryByRole("button", { name: /Aplicar a seleccionados/ })).not.toBeInTheDocument();

      // Select one conflict
      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ }));

      expect(screen.getByRole("button", { name: /Aplicar a seleccionados/ })).toBeInTheDocument();
      expect(screen.getByRole("combobox", { name: /Política para seleccionados/ })).toBeInTheDocument();
    });

    it("the bulk selector starts on Combinar", () => {
      renderPanel(twoConflictPreview);

      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar todos/ }));

      expect(screen.getByRole("combobox", { name: /Política para seleccionados/ })).toHaveValue("merge-fields");
    });

    it("apply-to-selected calls onPoliciesChange once with the selected conflicts", () => {
      const { onPoliciesChange } = renderPanel(twoConflictPreview);

      // Select both conflicts
      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar todos/ }));

      // Choose "overwrite" in the bulk selector
      fireEvent.change(screen.getByRole("combobox", { name: /Política para seleccionados/ }), {
        target: { value: "overwrite" }
      });

      fireEvent.click(screen.getByRole("button", { name: /Aplicar a seleccionados/ }));

      expect(onPoliciesChange).toHaveBeenCalledWith([0, 1], "overwrite");
      expect(onPoliciesChange).toHaveBeenCalledTimes(1);
    });

    it("apply-to-selected only targets selected conflicts, not all", () => {
      const { onPoliciesChange } = renderPanel(twoConflictPreview);

      // Select only conflict 0
      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ }));

      // Apply "skip" to selected
      fireEvent.change(screen.getByRole("combobox", { name: /Política para seleccionados/ }), {
        target: { value: "skip" }
      });
      fireEvent.click(screen.getByRole("button", { name: /Aplicar a seleccionados/ }));

      expect(onPoliciesChange).toHaveBeenCalledWith([0], "skip");
      expect(onPoliciesChange).toHaveBeenCalledTimes(1);
      // conflict 1 must not be touched
      expect(onPoliciesChange).not.toHaveBeenCalledWith(expect.arrayContaining([1]), expect.anything());
    });

    it("bulk-apply deselects all after applying", () => {
      renderPanel(twoConflictPreview);

      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar todos/ }));
      fireEvent.click(screen.getByRole("button", { name: /Aplicar a seleccionados/ }));

      // After apply, selection is cleared and the apply button disappears
      expect(screen.queryByRole("button", { name: /Aplicar a seleccionados/ })).not.toBeInTheDocument();
    });

    // --- apply-to-all shortcuts ---

    it("renders apply-to-all shortcut buttons for each policy", () => {
      renderPanel(twoConflictPreview);

      expect(screen.getByRole("button", { name: /Omitir a todos/ })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Sobrescribir a todos/ })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: /Combinar a todos/ })).toBeInTheDocument();
    });

    it("apply-to-all calls onPoliciesChange once with every conflict", () => {
      const { onPoliciesChange } = renderPanel(twoConflictPreview);

      fireEvent.click(screen.getByRole("button", { name: /Combinar a todos/ }));

      expect(onPoliciesChange).toHaveBeenCalledWith("all", "merge-fields");
      expect(onPoliciesChange).toHaveBeenCalledTimes(1);
    });

    // --- individual override after bulk apply ---

    it("individual radio still works after a bulk apply (per-conflict override)", () => {
      const { onPoliciesChange } = renderPanel(twoConflictPreview);

      // Bulk apply "skip" to all
      fireEvent.click(screen.getByRole("button", { name: /Omitir a todos/ }));
      expect(onPoliciesChange).toHaveBeenCalledTimes(1);

      // Now override conflict 0 individually to "merge-fields"
      const radios = screen.getAllByRole("radio", { name: "Combinar" });
      fireEvent.click(radios[0]!);

      expect(onPoliciesChange).toHaveBeenCalledWith([0], "merge-fields");
      expect(onPoliciesChange).toHaveBeenCalledTimes(2);
    });

    it("confirm button is enabled with the default policies", () => {
      renderPanel({
        ...twoConflictPreview,
        conflictedRecords: twoConflictPreview.conflictedRecords.map((c) => ({
          ...c,
          selectedPolicy: "merge-fields" as const
        }))
      });

      expect(screen.getByRole("button", { name: /Confirmar importación/ })).not.toBeDisabled();
    });

    // --- disabled state while mutating ---

    it("disables all multi-select controls while isMutating is true", () => {
      renderPanel(twoConflictPreview, { isMutating: true });

      expect(screen.getByRole("checkbox", { name: /Seleccionar todos/ })).toBeDisabled();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio A importado/ })).toBeDisabled();
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio B importado/ })).toBeDisabled();
      expect(screen.getByRole("button", { name: /Omitir a todos/ })).toBeDisabled();
      expect(screen.getByRole("button", { name: /Sobrescribir a todos/ })).toBeDisabled();
      expect(screen.getByRole("button", { name: /Combinar a todos/ })).toBeDisabled();
    });

    // --- no bulk toolbar for zero conflicts ---

    it("does not render the bulk toolbar when there are no conflicts", () => {
      renderPanel(basePreview);

      expect(screen.queryByRole("checkbox", { name: /Seleccionar todos/ })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /a todos/ })).not.toBeInTheDocument();
    });
  });

  // ---------------------------------------------------------------------------
  // Preview row pagination
  // ---------------------------------------------------------------------------
  describe("preview row pagination", () => {
    /** Build a preview with N accepted rows, rowNumber 2..N+1. */
    const makeRowsPreview = (count: number): CsvImportPreviewWithConflicts => ({
      ...basePreview,
      fileName: "large.csv",
      totalRowCount: count,
      validRowCount: count,
      recordCount: count,
      mergedRecordCount: count,
      createdCount: count,
      previewRows: Array.from({ length: count }, (_, i) => ({
        rowNumber: i + 2,
        status: "accepted" as const,
        displayName: `Registro ${i + 1}`
      }))
    });

    it("renders first-page rows when dataset fits in one page", () => {
      renderPanel(makeRowsPreview(3));

      expect(screen.getByText("Registro 1")).toBeInTheDocument();
      expect(screen.getByText("Registro 2")).toBeInTheDocument();
      expect(screen.getByText("Registro 3")).toBeInTheDocument();
    });

    it("does not render a pager when all rows fit on one page", () => {
      renderPanel(makeRowsPreview(3));

      expect(screen.queryByRole("navigation", { name: /Paginación de filas/ })).not.toBeInTheDocument();
    });

    it("renders a pager when rows exceed PREVIEW_ROWS_PER_PAGE (101 rows)", () => {
      renderPanel(makeRowsPreview(101));

      expect(screen.getByRole("navigation", { name: /Paginación de filas/ })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Página siguiente" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Página anterior" })).toBeInTheDocument();
    });

    it("first page shows exactly the first 100 rows and not row 101", () => {
      renderPanel(makeRowsPreview(101));

      expect(screen.getByText("Registro 1")).toBeInTheDocument();
      expect(screen.getByText("Registro 100")).toBeInTheDocument();
      // Row 101 is on page 2 — must not be in the DOM
      expect(screen.queryByText("Registro 101")).not.toBeInTheDocument();
    });

    it("navigating to the last page shows the final row", () => {
      renderPanel(makeRowsPreview(101));

      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      expect(screen.getByText("Registro 101")).toBeInTheDocument();
      // First page rows are no longer in the DOM
      expect(screen.queryByText("Registro 1")).not.toBeInTheDocument();
    });

    it("Página anterior button navigates back to page 1", () => {
      renderPanel(makeRowsPreview(101));

      const nextBtn = screen.getByRole("button", { name: "Página siguiente" });
      const prevBtn = screen.getByRole("button", { name: "Página anterior" });

      fireEvent.click(nextBtn); // → page 2
      expect(screen.getByText("Registro 101")).toBeInTheDocument();

      fireEvent.click(prevBtn); // → page 1
      expect(screen.getByText("Registro 1")).toBeInTheDocument();
      expect(screen.queryByText("Registro 101")).not.toBeInTheDocument();
    });

    it("Página anterior is disabled on page 1 and Página siguiente is disabled on the last page", () => {
      renderPanel(makeRowsPreview(101));

      expect(screen.getByRole("button", { name: "Página anterior" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Página siguiente" })).not.toBeDisabled();

      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      expect(screen.getByRole("button", { name: "Página siguiente" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Página anterior" })).not.toBeDisabled();
    });

    it("DOM row count never exceeds PREVIEW_ROWS_PER_PAGE even with 5000 rows", () => {
      renderPanel(makeRowsPreview(5000));

      const rows = document.querySelectorAll("tbody tr");
      expect(rows.length).toBeLessThanOrEqual(100);
    });

    it("labels bounded preview rows as a summary of the complete file", () => {
      renderPanel({
        ...makeRowsPreview(100),
        totalRowCount: 5000,
        validRowCount: 5000,
        recordCount: 5000,
        mergedRecordCount: 5000,
        createdCount: 5000
      });

      expect(screen.getByText("Filas del archivo (5000)")).toBeInTheDocument();
      expect(screen.getByText(/Mostrando las primeras 100 filas/)).toBeInTheDocument();
    });

    it("conflict selection persists across page navigation", () => {
      // Build a preview that has both a conflict AND enough rows to show a pager.
      const bigPreview: CsvImportPreviewWithConflicts = {
        ...makeRowsPreview(101),
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              id: "import-pg-0",
              type: "service",
              displayName: "Servicio Paginado importado",
              status: "active",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecord: {
              id: "existing-pg-0",
              type: "service",
              displayName: "Servicio Paginado actual",
              status: "active",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id"
          }
        ]
      };

      renderPanel(bigPreview);

      // Select the conflict
      fireEvent.click(screen.getByRole("checkbox", { name: /Seleccionar Servicio Paginado importado/ }));
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio Paginado importado/ })).toBeChecked();

      // Navigate to page 2
      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      // Navigate back to page 1
      fireEvent.click(screen.getByRole("button", { name: "Página anterior" }));

      // Conflict checkbox must still be checked — selection persisted
      expect(screen.getByRole("checkbox", { name: /Seleccionar Servicio Paginado importado/ })).toBeChecked();
    });

    it("shows the page range indicator when there are multiple pages", () => {
      renderPanel(makeRowsPreview(150));

      expect(screen.getByText(/filas 1–100 de 150/)).toBeInTheDocument();
    });

    it("does not show the page range indicator when all rows fit on one page", () => {
      renderPanel(makeRowsPreview(50));

      expect(screen.queryByText(/filas 1–/)).not.toBeInTheDocument();
    });

    it("resets to page 1 when a new preview with a different importToken is provided", () => {
      const previewA: CsvImportPreviewWithConflicts = {
        ...makeRowsPreview(101),
        importToken: "token-A"
      };
      const previewB: CsvImportPreviewWithConflicts = {
        ...makeRowsPreview(101),
        importToken: "token-B",
        previewRows: Array.from({ length: 101 }, (_, i) => ({
          rowNumber: i + 2,
          status: "accepted" as const,
          displayName: `Preview B ${i + 1}`
        }))
      };

      const onConfirm = vi.fn();
      const onClose = vi.fn();
      const onPoliciesChange = vi.fn();

      const { rerender } = render(
        <CsvImportPreviewPanel
          preview={previewA}
          isImporting={false}
          isMutating={false}
          onConfirm={onConfirm}
          onPoliciesChange={onPoliciesChange}
          onClose={onClose}
        />
      );

      // Navigate to page 2 on preview A.
      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));
      expect(screen.queryByText("Registro 1")).not.toBeInTheDocument();
      expect(screen.getByText("Registro 101")).toBeInTheDocument();

      // Swap in a completely new preview (different importToken).
      rerender(
        <CsvImportPreviewPanel
          preview={previewB}
          isImporting={false}
          isMutating={false}
          onConfirm={onConfirm}
          onPoliciesChange={onPoliciesChange}
          onClose={onClose}
        />
      );

      // Pager must be back on page 1: indicator reads "1" and first-page rows are visible.
      expect(screen.getByRole("navigation", { name: /Paginación de filas/ })).toBeInTheDocument();
      // Use selector to avoid matching the sr-only live region that also contains "Página"
      expect(screen.getByText(/Página/, { selector: 'span:not([role="status"])' })).toHaveTextContent("Página 1 de 2");
      expect(screen.getByText("Preview B 1")).toBeInTheDocument();
      expect(screen.queryByText("Preview B 101")).not.toBeInTheDocument();
    });
  });

  // ---------------------------------------------------------------------------
  // Conflict record pagination
  // ---------------------------------------------------------------------------
  describe("conflict pagination", () => {
    /** Build a preview with N conflict records, each with a distinct recordIndex. */
    const makeConflictsPreview = (count: number): CsvImportPreviewWithConflicts => ({
      ...basePreview,
      fileName: "many-conflicts.csv",
      totalRowCount: count,
      validRowCount: count,
      recordCount: count,
      mergedRecordCount: count,
      updatedCount: count,
      conflictCount: count,
      conflictedRecords: Array.from({ length: count }, (_, i) => ({
        recordIndex: i,
        importedRecord: {
          beepers: [],
          id: `import-pg-${i}`,
          displayName: `Importado ${i + 1}`,
          phones: [],
          emails: [],
          socials: []
        },
        matchingRecord: {
          beepers: [],
          id: `existing-pg-${i}`,
          displayName: `Existente ${i + 1}`,
          phones: [],
          emails: [],
          socials: []
        },
        matchingRecordIndex: i,
        matchingRecordSource: "existing" as const,
        conflictType: "external-id-match" as const,
        conflictReasonKey: "conflict_reason.external_id"
      }))
    });

    it("renders only the first 20 conflict cards when there are 50 conflicts", () => {
      renderPanel(makeConflictsPreview(50));

      // Page 1: records 0–19 (displayed as "Importado 1" through "Importado 20")
      expect(screen.getByText("Importado 1")).toBeInTheDocument();
      expect(screen.getByText("Importado 20")).toBeInTheDocument();
      // Record 21 is on page 2 — must not be in the DOM
      expect(screen.queryByText("Importado 21")).not.toBeInTheDocument();
    });

    it("navigating to page 2 shows the next 20 conflicts", () => {
      renderPanel(makeConflictsPreview(50));

      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      // Page 2: records 20–39 (displayed as "Importado 21" through "Importado 40")
      expect(screen.getByText("Importado 21")).toBeInTheDocument();
      expect(screen.getByText("Importado 40")).toBeInTheDocument();
      // Page 1 records must no longer be in the DOM
      expect(screen.queryByText("Importado 1")).not.toBeInTheDocument();
    });

    it("selection persists across conflict page navigation", () => {
      renderPanel(makeConflictsPreview(50));

      // Select first conflict on page 1 (recordIndex 0 → displayName "Importado 1")
      const selectFirstConflict = () =>
        screen.getByRole("checkbox", { name: "Seleccionar Importado 1 (conflicto 1)" });
      fireEvent.click(selectFirstConflict());
      expect(selectFirstConflict()).toBeChecked();

      // Navigate to page 2
      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      // Navigate back to page 1
      fireEvent.click(screen.getByRole("button", { name: "Página anterior" }));

      // Selection must have persisted across page navigation
      expect(selectFirstConflict()).toBeChecked();
    });

    it("clears bulk selection when a replacement preview is shown", () => {
      const previewA = makeConflictsPreview(2);
      const previewB = { ...makeConflictsPreview(2), importToken: "replacement-token" };
      const onPoliciesChange = vi.fn();
      const { rerender } = render(
        <CsvImportPreviewPanel
          preview={previewA}
          isImporting={false}
          isMutating={false}
          onConfirm={vi.fn()}
          onPoliciesChange={onPoliciesChange}
          onClose={vi.fn()}
        />
      );

      fireEvent.click(screen.getByRole("checkbox", { name: "Seleccionar Importado 1 (conflicto 1)" }));
      expect(screen.getByRole("button", { name: /Aplicar a seleccionados/ })).toBeInTheDocument();

      rerender(
        <CsvImportPreviewPanel
          preview={previewB}
          isImporting={false}
          isMutating={false}
          onConfirm={vi.fn()}
          onPoliciesChange={onPoliciesChange}
          onClose={vi.fn()}
        />
      );

      expect(screen.queryByRole("button", { name: /Aplicar a seleccionados/ })).not.toBeInTheDocument();
      expect(screen.getByRole("checkbox", { name: "Seleccionar Importado 1 (conflicto 1)" })).not.toBeChecked();
    });

    it("does not render conflict pagination when conflicts count is at or below the page size", () => {
      renderPanel(makeConflictsPreview(20));

      expect(screen.queryByRole("navigation", { name: /Navegación de conflictos/ })).not.toBeInTheDocument();
    });

    it("renders conflict pagination nav when conflict count exceeds the page size", () => {
      renderPanel(makeConflictsPreview(21));

      expect(screen.getByRole("navigation", { name: /Navegación de conflictos/ })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Página siguiente" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Página anterior" })).toBeInTheDocument();
    });

    it("Página anterior is disabled on page 1 and Página siguiente is disabled on the last page", () => {
      renderPanel(makeConflictsPreview(50));

      expect(screen.getByRole("button", { name: "Página anterior" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Página siguiente" })).not.toBeDisabled();

      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));
      fireEvent.click(screen.getByRole("button", { name: "Página siguiente" }));

      expect(screen.getByRole("button", { name: "Página siguiente" })).toBeDisabled();
      expect(screen.getByRole("button", { name: "Página anterior" })).not.toBeDisabled();
    });

  });

  // ---------------------------------------------------------------------------
  // Policy option consequence descriptions and aria-describedby
  // ---------------------------------------------------------------------------
  describe("policy option descriptions", () => {
    const conflictWithPoliciesPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "policy-desc.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "import-pd-1",
            displayName: "Registro importado",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: "existing-pd-1",
            displayName: "Registro existente",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    };

    it("renders the Omitir description in the DOM", () => {
      renderPanel(conflictWithPoliciesPreview);

      expect(
        screen.getByText("La fila del CSV no se importa; el contacto existente no cambia.")
      ).toBeInTheDocument();
    });

    it("renders the Sobrescribir description in the DOM", () => {
      renderPanel(conflictWithPoliciesPreview);

      expect(
        screen.getByText(
          "El contacto existente se reemplaza con los datos del CSV. Los datos actuales se perderán."
        )
      ).toBeInTheDocument();
    });

    it("renders the Combinar description in the DOM", () => {
      renderPanel(conflictWithPoliciesPreview);

      expect(
        screen.getByText(
          "Rellena los campos vacíos del contacto existente con los datos del archivo; los valores ya guardados se conservan. Los teléfonos, correos, etiquetas y campos personalizados se añaden; de los buscas se añaden los que falten y se conservan los guardados."
        )
      ).toBeInTheDocument();
    });

    it("skip radio input has aria-describedby pointing to its description element", () => {
      renderPanel(conflictWithPoliciesPreview);

      const radio = screen.getByRole("radio", { name: "Omitir" });
      const descId = radio.getAttribute("aria-describedby");
      expect(descId).toBeTruthy();
      const descEl = document.getElementById(descId!);
      expect(descEl).toBeInTheDocument();
      expect(descEl).toHaveTextContent(
        "La fila del CSV no se importa; el contacto existente no cambia."
      );
    });

    it("overwrite radio input has aria-describedby pointing to its description element", () => {
      renderPanel(conflictWithPoliciesPreview);

      const radio = screen.getByRole("radio", { name: "Sobrescribir" });
      const descId = radio.getAttribute("aria-describedby");
      expect(descId).toBeTruthy();
      const descEl = document.getElementById(descId!);
      expect(descEl).toBeInTheDocument();
      expect(descEl).toHaveTextContent(
        "El contacto existente se reemplaza con los datos del CSV. Los datos actuales se perderán."
      );
    });

    it("merge-fields radio input has aria-describedby pointing to its description element", () => {
      renderPanel(conflictWithPoliciesPreview);

      const radio = screen.getByRole("radio", { name: "Combinar" });
      const descId = radio.getAttribute("aria-describedby");
      expect(descId).toBeTruthy();
      const descEl = document.getElementById(descId!);
      expect(descEl).toBeInTheDocument();
      expect(descEl).toHaveTextContent(
        "Rellena los campos vacíos del contacto existente con los datos del archivo; los valores ya guardados se conservan. Los teléfonos, correos, etiquetas y campos personalizados se añaden; de los buscas se añaden los que falten y se conservan los guardados."
      );
    });
  });

  // ---------------------------------------------------------------------------
  // Privacy + copy policy assertions
  // ---------------------------------------------------------------------------
  describe("privacy and jargon policy", () => {
    it("does not render the raw external ID value for external_id conflicts", () => {
      // The matchingFieldValue for external-id-match must never surface to the user.
      // Even if the payload still contains one (e.g., older IPC version), the renderer
      // must suppress it. This test asserts the policy end-to-end.
      renderPanel({
        ...basePreview,
        fileName: "privacy-check.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-priv-1",
              displayName: "Consulta Externa",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-priv-1",
              displayName: "Consulta Externa actual",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id",
            // raw machine ID — must not appear in rendered output
            matchingFieldValue: "ID-RAW-12345"
          }
        ]
      });

      // The human-readable reason label must be present
      expect(screen.getByText(/Este contacto ya existe en la agenda/)).toBeInTheDocument();

      // The raw internal identifier must not appear anywhere in the rendered output
      expect(screen.queryByText(/ID-RAW-12345/)).not.toBeInTheDocument();
      expect(document.body.textContent).not.toContain("ID-RAW-12345");
    });

    it("rendered conflict panel does not contain jargon terms banned by the copy policy", () => {
      // Regression guard: ensure no banned anglicisms or internal jargon surface
      // in the conflict-resolution UI after the copy pass.
      renderPanel({
        ...basePreview,
        fileName: "jargon-check.csv",
        totalRowCount: 1,
        validRowCount: 1,
        recordCount: 1,
        mergedRecordCount: 1,
        updatedCount: 1,
        conflictCount: 1,
        conflictedRecords: [
          {
            recordIndex: 0,
            importedRecord: {
              beepers: [],
              id: "import-jargon-1",
              displayName: "Mostrador importado",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecord: {
              beepers: [],
              id: "existing-jargon-1",
              displayName: "Mostrador actual",
              phones: [],
              emails: [],
              socials: []
            },
            matchingRecordIndex: 0,
            matchingRecordSource: "existing",
            conflictType: "external-id-match",
            conflictReasonKey: "conflict_reason.external_id"
          }
        ]
      });

      const body = document.body.textContent ?? "";
      // None of these jargon terms should appear in user-facing copy
      expect(body).not.toMatch(/\bdataset\b/i);
      expect(body).not.toMatch(/\bbackup\b/i);
      expect(body).not.toMatch(/\bdestructiva\b/i);
    });
  });

  // ---------------------------------------------------------------------------
  // UX and a11y improvements (P1 batch)
  // ---------------------------------------------------------------------------
  describe("UX and a11y improvements", () => {
    /** One unresolved conflict — used for most of the tests below. */
    const oneConflictPreview: CsvImportPreviewWithConflicts = {
      ...basePreview,
      fileName: "conflict-ux.csv",
      totalRowCount: 1,
      validRowCount: 1,
      recordCount: 1,
      mergedRecordCount: 1,
      updatedCount: 1,
      conflictCount: 1,
      conflictedRecords: [
        {
          recordIndex: 0,
          importedRecord: {
            beepers: [],
            id: "import-conflict-ux-0",
            displayName: "Registro ",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: "existing-conflict-ux-0",
            displayName: "Registro existente ",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 0,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    };

    // Item 3 — resolution counter

    it("does not render a resolved counter", () => {
      renderPanel(basePreview);

      expect(screen.queryByText(/de \d+ resueltos/)).not.toBeInTheDocument();
    });

    // Item 2 — single CTA in sticky footer

    it("has exactly one Confirmar importación button (sticky footer, no duplicate in header)", () => {
      renderPanel(oneConflictPreview);

      const btns = screen.getAllByRole("button", { name: /Confirmar importación/ });
      expect(btns).toHaveLength(1);
    });

    // Close guard: window.confirm replaced with shared ConfirmDialog.

    /** Preview with two conflicts, one resolved — used by the partial-resolution guard tests. */
    const twoConflictsOneResolvedPreview: CsvImportPreviewWithConflicts = {
      ...oneConflictPreview,
      conflictCount: 2,
      conflictedRecords: [
        {
          ...oneConflictPreview.conflictedRecords[0]!,
          recordIndex: 0,
          selectedPolicy: "skip" as const
        },
        {
          recordIndex: 1,
          importedRecord: {
            beepers: [],
            id: "import-conflict-ux-1",
            displayName: "Registro  B",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: "existing-conflict-ux-1",
            displayName: "Existente  B",
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: 1,
          matchingRecordSource: "existing",
          conflictType: "external-id-match",
          conflictReasonKey: "conflict_reason.external_id"
        }
      ]
    };

    it("shows the accessible ConfirmDialog (not window.confirm) before closing when a conflict was changed from the default", () => {
      const confirmSpy = vi.spyOn(window, "confirm");

      const { onClose } = renderPanel(twoConflictsOneResolvedPreview);

      fireEvent.click(screen.getByRole("button", { name: /Cerrar vista previa/ }));

      // window.confirm must never be used for this flow anymore.
      expect(confirmSpy).not.toHaveBeenCalled();
      // The panel is not closed yet — awaiting the operator's decision in the dialog.
      expect(onClose).not.toHaveBeenCalled();

      const dialog = screen.getByRole("dialog", { name: "Cerrar vista previa" });
      expect(dialog).toHaveTextContent("Has cambiado la decisión de algún conflicto. Si cierras sin importar el archivo, se perderá ese cambio.");
      expect(within(dialog).getByRole("button", { name: "Cerrar igualmente" })).toBeInTheDocument();
      expect(within(dialog).getByRole("button", { name: "Cancelar" })).toBeInTheDocument();

      confirmSpy.mockRestore();
    });

    it("cancel: dismisses the ConfirmDialog, leaves state unchanged, and restores focus to the trigger button", async () => {
      const { onClose } = renderPanel(twoConflictsOneResolvedPreview);

      const closeTrigger = screen.getByRole("button", { name: /Cerrar vista previa/ });
      fireEvent.click(closeTrigger);

      const dialog = screen.getByRole("dialog", { name: "Cerrar vista previa" });
      fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));

      // Dialog closes, onClose is never invoked — state (unresolved conflicts) is preserved.
      expect(screen.queryByRole("dialog", { name: "Cerrar vista previa" })).not.toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();

      // Focus is restored to the "Cerrar vista previa" button that triggered the dialog.
      await waitFor(() => {
        expect(closeTrigger).toHaveFocus();
      });
    });

    it("confirm: proceeds with the discard by calling onClose", () => {
      const { onClose } = renderPanel(twoConflictsOneResolvedPreview);

      fireEvent.click(screen.getByRole("button", { name: /Cerrar vista previa/ }));

      const dialog = screen.getByRole("dialog", { name: "Cerrar vista previa" });
      fireEvent.click(within(dialog).getByRole("button", { name: "Cerrar igualmente" }));

      // Dialog closes and the panel-level onClose is invoked exactly once — the parent
      // (ImportExportPage) owns unmounting the panel and restoring focus to its own
      // trigger button once this fires.
      expect(screen.queryByRole("dialog", { name: "Cerrar vista previa" })).not.toBeInTheDocument();
      expect(onClose).toHaveBeenCalledOnce();
    });

    it("cannot be closed while the policies are still being applied", () => {
      renderPanel(oneConflictPreview, { isCommittingPolicies: true });

      expect(screen.getByRole("button", { name: /Cerrar vista previa/ })).toBeDisabled();
    });

    it("closes without showing the ConfirmDialog while every conflict still has the default policy", () => {
      const { onClose } = renderPanel({
        ...oneConflictPreview,
        conflictedRecords: [{ ...oneConflictPreview.conflictedRecords[0]!, selectedPolicy: "merge-fields" as const }]
      });

      expect(screen.getByRole("radio", { name: "Combinar" })).toBeChecked();
      fireEvent.click(screen.getByRole("button", { name: /Cerrar vista previa/ }));

      expect(screen.queryByRole("dialog", { name: "Cerrar vista previa" })).not.toBeInTheDocument();
      expect(onClose).toHaveBeenCalledOnce();
    });

    it("closes without showing the ConfirmDialog when no policies have been resolved yet", () => {
      const { onClose } = renderPanel(oneConflictPreview);

      fireEvent.click(screen.getByRole("button", { name: /Cerrar vista previa/ }));

      expect(screen.queryByRole("dialog", { name: "Cerrar vista previa" })).not.toBeInTheDocument();
      expect(onClose).toHaveBeenCalledOnce();
    });

    // Finding B (PR111): resolving every conflict does NOT persist anything by
    // itself — selectedPolicy choices only take effect once "Confirmar
    // importación" (onConfirm) is clicked. So closing at 100% resolved but
    // pre-confirm must still warn, or all resolution work is silently lost.
    it("shows the ConfirmDialog even when all conflicts are resolved (work would still be lost)", () => {
      const { onClose } = renderPanel({
        ...oneConflictPreview,
        conflictedRecords: [
          { ...oneConflictPreview.conflictedRecords[0]!, selectedPolicy: "overwrite" as const }
        ]
      });

      fireEvent.click(screen.getByRole("button", { name: /Cerrar vista previa/ }));

      expect(screen.getByRole("dialog", { name: "Cerrar vista previa" })).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();
    });

    // Item 6 — aria-required on policy radios

    it("all policy radio inputs carry aria-required='true'", () => {
      renderPanel(oneConflictPreview);

      expect(screen.getByRole("radio", { name: "Omitir" })).toHaveAttribute("aria-required", "true");
      expect(screen.getByRole("radio", { name: "Sobrescribir" })).toHaveAttribute("aria-required", "true");
      expect(screen.getByRole("radio", { name: "Combinar" })).toHaveAttribute("aria-required", "true");
    });

    // Item 7 — live regions in pagination navs

    it("conflict pagination nav contains an aria-live='polite' region for SR announcements", () => {
      const manyConflicts: CsvImportPreviewWithConflicts = {
        ...basePreview,
        fileName: "many.csv",
        totalRowCount: 21,
        validRowCount: 21,
        recordCount: 21,
        mergedRecordCount: 21,
        updatedCount: 21,
        conflictCount: 21,
        conflictedRecords: Array.from({ length: 21 }, (_, i) => ({
          recordIndex: i,
          importedRecord: {
            beepers: [],
            id: `imp-conflict-ux-${i}`,
            displayName: `Importado  ${i + 1}`,
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecord: {
            beepers: [],
            id: `ex-conflict-ux-${i}`,
            displayName: `Existente  ${i + 1}`,
            phones: [],
            emails: [],
            socials: []
          },
          matchingRecordIndex: i,
          matchingRecordSource: "existing" as const,
          conflictType: "external-id-match" as const,
          conflictReasonKey: "conflict_reason.external_id"
        }))
      };
      renderPanel(manyConflicts);

      const conflictNav = screen.getByRole("navigation", { name: /Navegación de conflictos/ });
      const liveRegion = conflictNav.querySelector("[aria-live='polite']");
      expect(liveRegion).toBeInTheDocument();
    });

    it("preview row pagination nav contains an aria-live='polite' region for SR announcements", () => {
      const manyRows: CsvImportPreviewWithConflicts = {
        ...basePreview,
        fileName: "rows.csv",
        totalRowCount: 101,
        validRowCount: 101,
        recordCount: 101,
        mergedRecordCount: 101,
        createdCount: 101,
        previewRows: Array.from({ length: 101 }, (_, i) => ({
          rowNumber: i + 2,
          status: "accepted" as const,
          displayName: `Fila  ${i + 1}`
        }))
      };
      renderPanel(manyRows);

      const rowNav = screen.getByRole("navigation", { name: /Paginación de filas/ });
      const liveRegion = rowNav.querySelector("[aria-live='polite']");
      expect(liveRegion).toBeInTheDocument();
    });
  });
});
