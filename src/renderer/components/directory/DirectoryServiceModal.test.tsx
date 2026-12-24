import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ContactRecord } from "../../../shared/types/contact";
import { DIRECTORY_INDEX_ITEMS } from "../../services/directory-index";
import { DirectoryServiceModal } from "./DirectoryServiceModal";

const makeRecord = (id: string, displayName: string, department: string, legacyHiddenFlag = false): ContactRecord => ({
  id,
  externalId: id,
  type: "service",
  displayName,
  organization: { department },
  contactMethods: {
    // A stored phone may still carry the removed hidden-phone flag; it must not affect display.
    phones: [{ id: `${id}-p`, label: "General", number: "928000000", kind: "internal", isPrimary: true, noPatientSharing: legacyHiddenFlag }],
    emails: [],
    socials: []
  },
  beepers: [],
  aliases: [],
  tags: [],
  status: "active",
  source: { externalId: id, sheetSlug: "test", sheetRow: "1" },
  audit: { createdAt: "2026-01-01T00:00:00Z", updatedAt: "2026-01-01T00:00:00Z", createdBy: "test", updatedBy: "test" }
});

const sindicatos = Array.from({ length: 11 }, (_, index) => makeRecord(`s${index}`, index === 3 ? "Delegado Zeta" : `Delegado ${index}`, "Sindicatos"));
const records = [...sindicatos, makeRecord("a1", "Mostrador", "Almacenes")];
const BOX = { left: 100, right: 500, top: 100, bottom: 400, width: 400, height: 300, x: 100, y: 100, toJSON: () => ({}) };
const item = (label: string) => DIRECTORY_INDEX_ITEMS.find((candidate) => candidate.label === label)!;

const renderModal = (label: string, onClose = vi.fn()) => {
  render(<DirectoryServiceModal item={item(label)} records={records} onClose={onClose} />);
  return { onClose, dialog: screen.getByRole("dialog", { name: label }) };
};

describe("DirectoryServiceModal", () => {
  afterEach(cleanup);

  it("is titled with the label and lists only that service", () => {
    const { dialog } = renderModal("Sindicatos");

    expect(within(dialog).getByText("11 resultados")).toBeInTheDocument();
    expect(within(dialog).queryByText("Mostrador")).not.toBeInTheDocument();
  });

  it("lists a contact by its department, not by a service name in its text", () => {
    const mentioning = [
      makeRecord("q1", "QX Programados Tarde (Administrativo)", "Quirófanos"),
      makeRecord("q2", "Teléfono Emergencias - Quirófano", "Quirófanos"),
      makeRecord("e1", "Puesto de guardia", "Telefonos Emergencias"),
      makeRecord("ad1", "Mostrador", "Admisión Central")
    ];
    const open = (label: string) => {
      cleanup();
      render(<DirectoryServiceModal item={item(label)} records={mentioning} onClose={vi.fn()} />);
      return screen.getByRole("dialog", { name: label });
    };

    expect(within(open("Admisión central")).getAllByRole("listitem")).toHaveLength(1);
    expect(within(open("Admisión central")).queryByText(/QX Programados/)).not.toBeInTheDocument();
    expect(within(open("Emergencias")).getAllByRole("listitem")).toHaveLength(1);
    expect(within(open("Emergencias")).queryByText(/Teléfono Emergencias/)).not.toBeInTheDocument();
    expect(within(open("Quirófanos")).getAllByRole("listitem")).toHaveLength(2);
  });

  it("filters inside the dialog with its own search and says 1 resultado", () => {
    const { dialog } = renderModal("Sindicatos");

    fireEvent.change(within(dialog).getByLabelText("Buscar"), { target: { value: "Zeta" } });

    expect(within(dialog).getByText("1 resultado")).toBeInTheDocument();
  });

  it("paginates the service's results ten at a time", () => {
    const { dialog } = renderModal("Sindicatos");
    expect(within(dialog).getAllByRole("listitem")).toHaveLength(10);

    fireEvent.click(within(dialog).getByRole("button", { name: "Ir a la página 2" }));

    expect(within(dialog).getAllByRole("listitem")).toHaveLength(1);
  });

  it("explains an empty service and keeps the no-results sentence for a failed search", () => {
    const { dialog } = renderModal("Geriatría");
    expect(within(dialog).getByText("0 resultados")).toBeInTheDocument();
    expect(within(dialog).getByText("No hay contactos en este servicio.")).toBeInTheDocument();

    fireEvent.change(within(dialog).getByLabelText("Buscar"), { target: { value: "zzzqqq" } });

    expect(within(dialog).getByText("No se han encontrado resultados para esta búsqueda.")).toBeInTheDocument();
  });

  it("focuses its search box on open", () => {
    const { dialog } = renderModal("Sindicatos");

    expect(within(dialog).getByLabelText("Buscar")).toHaveFocus();
  });

  it("asks to close with Cerrar and with Escape", () => {
    const { dialog, onClose } = renderModal("Sindicatos");

    fireEvent.click(within(dialog).getByRole("button", { name: "Cerrar" }));
    fireEvent(dialog, new Event("cancel", { cancelable: true }));

    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("shows the number of a stored phone that still carries the removed hidden-phone flag", () => {
    render(
      <DirectoryServiceModal item={item("Almacenes")} records={[makeRecord("h1", "Oculto", "Almacenes", true)]} onClose={() => undefined} />
    );
    const dialog = screen.getByRole("dialog", { name: "Almacenes" });

    expect(within(dialog).getByText("928000000")).toBeInTheDocument();
    expect(within(dialog).queryByText(/No facilitar|Ver teléfono|Corto/)).not.toBeInTheDocument();
  });

  describe("fixed frame", () => {
    const sizeClasses = (element: HTMLElement) => element.className.split(/\s+/).filter((name) => /^(h-|max-h-|min-h-|w-|max-w-)/.test(name));

    it("has the fixed-height class on the dialog", () => {
      const { dialog } = renderModal("Sindicatos");

      expect(sizeClasses(dialog)).toContain("h-[min(90vh,52rem)]");
    });

    it("has the scroll and minimum-height classes on the result list", () => {
      const { dialog } = renderModal("Sindicatos");

      const list = within(dialog).getByRole("list", { name: "Resultados de Sindicatos" });

      expect(list).toHaveClass("min-h-32", "flex-1", "overflow-y-auto");
    });
  });

  describe("result list scroll", () => {
    const scrolledList = (dialog: HTMLElement) => {
      const list = within(dialog).getByRole("list", { name: "Resultados de Sindicatos" });
      list.scrollTop = 120;
      return list;
    };

    it("goes back to the top when the query changes", () => {
      const { dialog } = renderModal("Sindicatos");
      const list = scrolledList(dialog);

      fireEvent.change(within(dialog).getByLabelText("Buscar"), { target: { value: "Delegado" } });

      expect(list.scrollTop).toBe(0);
    });

    it("goes back to the top when the page changes", () => {
      const { dialog } = renderModal("Sindicatos");
      const list = scrolledList(dialog);

      fireEvent.click(within(dialog).getByRole("button", { name: "Ir a la página 2" }));

      expect(list.scrollTop).toBe(0);
    });
  });

  describe("backdrop click, with real events on the dialog element", () => {
    const setup = () => {
      const { dialog, onClose } = renderModal("Sindicatos");
      dialog.getBoundingClientRect = () => BOX as DOMRect;
      return { dialog, onClose, title: within(dialog).getByRole("heading", { name: "Sindicatos" }) };
    };
    const OUTSIDE = { clientX: 10, clientY: 10 };
    const INSIDE = { clientX: 200, clientY: 200 };

    it("closes when the press and the release both land outside the dialog box", () => {
      const { dialog, onClose } = setup();

      fireEvent.mouseDown(dialog, OUTSIDE);
      fireEvent.click(dialog, OUTSIDE);

      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it("does not close when the press and the release both land inside the box", () => {
      const { dialog, onClose } = setup();

      fireEvent.mouseDown(dialog, INSIDE);
      fireEvent.click(dialog, INSIDE);

      expect(onClose).not.toHaveBeenCalled();
    });

    it("does not close when the press is inside the box and the release outside", () => {
      const { dialog, onClose } = setup();

      fireEvent.mouseDown(dialog, INSIDE);
      fireEvent.click(dialog, OUTSIDE);

      expect(onClose).not.toHaveBeenCalled();
    });

    it("does not close when the press is outside the box and the release inside", () => {
      const { dialog, onClose } = setup();

      fireEvent.mouseDown(dialog, OUTSIDE);
      fireEvent.click(dialog, INSIDE);

      expect(onClose).not.toHaveBeenCalled();
    });

    it("does not close when the press lands on the content", () => {
      const { dialog, onClose, title } = setup();

      fireEvent.mouseDown(title, OUTSIDE);
      fireEvent.click(dialog, OUTSIDE);

      expect(onClose).not.toHaveBeenCalled();
    });

    it("does not close when the release lands on the content", () => {
      const { dialog, onClose, title } = setup();

      fireEvent.mouseDown(dialog, OUTSIDE);
      fireEvent.click(title, OUTSIDE);

      expect(onClose).not.toHaveBeenCalled();
    });
  });
});
