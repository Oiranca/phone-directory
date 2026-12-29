import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ToastProvider } from "../feedback/ToastRegion";
import { NameMergeSection } from "./NameMergeSection";
import { useAppStore } from "../../store/useAppStore";
import { defaultContacts } from "../../../shared/fixtures/defaultContacts";
import type { NameMergePreview } from "../../../shared/schemas/name-merge.schema";

const preview: NameMergePreview = {
  groupCount: 2,
  removedCount: 3,
  addedPhoneCount: 4,
  differingGroupCount: 1,
  differingGroups: [{ displayName: "Admisión", cardCount: 2, fields: ["role", "locationText"] }],
  fingerprint: "abc"
};

const plainPreview: NameMergePreview = { ...preview, differingGroupCount: 0, differingGroups: [] };

const previewNameMerge = vi.fn();
const confirmNameMerge = vi.fn();
const onMerged = vi.fn();
const hasDismissedPairs = vi.fn(() => false);

const renderSection = () =>
  render(
    <ToastProvider>
      <NameMergeSection onMerged={onMerged} hasDismissedPairs={hasDismissedPairs} />
    </ToastProvider>
  );

const openDialog = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Unir por nombre, servicio y departamento" }));
  return screen.findByRole("dialog");
};

describe("NameMergeSection", () => {
  beforeEach(() => {
    Object.defineProperty(window, "hospitalDirectory", { configurable: true, value: { previewNameMerge, confirmNameMerge } });
    HTMLDialogElement.prototype.showModal = function showModal() { this.setAttribute("open", ""); };
    HTMLDialogElement.prototype.close = function close() { this.removeAttribute("open"); };
    previewNameMerge.mockResolvedValue(preview);
    confirmNameMerge.mockResolvedValue({ groupCount: 2, removedCount: 3, addedPhoneCount: 4, differingGroupCount: 1, contacts: defaultContacts });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("shows nothing but the heading, the sentence and the button until asked", () => {
    renderSection();

    expect(screen.getByRole("heading", { name: "Unir contactos con el mismo nombre, servicio y departamento" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(previewNameMerge).not.toHaveBeenCalled();
  });

  it("lists the counts and the backup in the confirmation", async () => {
    renderSection();

    const dialog = await openDialog();

    expect(within(dialog).getByText("Se conserva el dato del contacto que se queda.")).toBeInTheDocument();
    expect(within(dialog).getByText("2 nombres repetidos: se quitan 3 contactos y se añaden 4 teléfonos a los contactos que se quedan. Antes se guarda una copia de seguridad.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Unir" })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Cancelar" })).toBeInTheDocument();
  });

  it("warns about lost values and names the differing fields in Spanish", async () => {
    renderSection();

    const dialog = await openDialog();

    expect(within(dialog).getByRole("alert")).toHaveTextContent("1 nombre tiene datos que no coinciden entre sus contactos. Al unir se pierden: cargo, ubicación.");
    expect(within(dialog).getByRole("alert")).toHaveTextContent("Al unir se pierden");
    const item = within(dialog).getByRole("listitem");
    expect(item).toHaveTextContent("Admisión (2 contactos): distinto en cargo, ubicación");
  });

  it("names the phone, email and social details a merge loses in Spanish", async () => {
    previewNameMerge.mockResolvedValue({ ...preview, differingGroups: [{ displayName: "Admisión", cardCount: 2, fields: ["phoneLabel", "phoneNotes", "phoneExternalNumbers", "emailLabel", "socialLabel"] }] });
    renderSection();

    const dialog = await openDialog();

    expect(within(dialog).getByRole("listitem")).toHaveTextContent("distinto en etiqueta de teléfono, notas de teléfono, números externos del teléfono, etiqueta de correo, etiqueta de red social");
  });

  it("shows no warning or list when no group loses values", async () => {
    previewNameMerge.mockResolvedValue(plainPreview);
    renderSection();

    const dialog = await openDialog();

    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("list")).not.toBeInTheDocument();
  });

  it("says there is nothing to merge and opens no dialog", async () => {
    previewNameMerge.mockResolvedValue({ ...plainPreview, groupCount: 0, removedCount: 0, addedPhoneCount: 0 });
    renderSection();

    fireEvent.click(screen.getByRole("button", { name: "Unir por nombre, servicio y departamento" }));

    expect(await screen.findByText("No hay contactos que unir: ningún contacto con servicio y teléfono repite el nombre, servicio y departamento de otro.")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("sends the previewed fingerprint, stores the contacts, reports the counts and refreshes", async () => {
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await screen.findByText("Se unieron 2 nombres repetidos: se quitaron 3 contactos y se añadieron 4 teléfonos.")).toBeInTheDocument();
    expect(confirmNameMerge).toHaveBeenCalledWith("abc");
    expect(useAppStore.getState().contacts).toEqual(defaultContacts);
    expect(onMerged).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("disables both buttons and says so while the merge runs", async () => {
    confirmNameMerge.mockReturnValue(new Promise(() => undefined));
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await within(dialog).findByText("Uniendo contactos…")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Unir" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "Cancelar" })).toBeDisabled();
  });

  it("shows the reason of a stale preview, closes the dialog and refreshes nothing", async () => {
    confirmNameMerge.mockRejectedValue("Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.");
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await screen.findByText("Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.")).toBeInTheDocument();
    expect(onMerged).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("shows a Spanish message when the preview fails", async () => {
    previewNameMerge.mockRejectedValue(new Error(""));
    renderSection();

    fireEvent.click(screen.getByRole("button", { name: "Unir por nombre, servicio y departamento" }));

    expect(await screen.findByText("No se pudo preparar la fusión. Inténtalo de nuevo.")).toBeInTheDocument();
  });

  it("mentions the pairs marked as different only when there are some", async () => {
    renderSection();
    let dialog = await openDialog();
    expect(within(dialog).queryByText(/marcados como distintos/)).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    hasDismissedPairs.mockReturnValue(true);
    dialog = await openDialog();

    expect(within(dialog).getByText("Los contactos marcados como distintos también se unen si coinciden en nombre, servicio y departamento.")).toBeInTheDocument();
  });

  it("has an empty status line while idle, so a later message is announced", () => {
    renderSection();

    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("says no phones were added in the success toast", async () => {
    confirmNameMerge.mockResolvedValue({ groupCount: 1, removedCount: 1, addedPhoneCount: 0, differingGroupCount: 0, contacts: defaultContacts });
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await screen.findByText("Se unió 1 nombre repetido: se quitó 1 contacto y no se añadieron teléfonos.")).toBeInTheDocument();
  });

  it.each([
    "Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.",
    "Los contactos guardados no tienen un formato válido. No se ha cambiado nada. Avisa a informática.",
    "No se pudieron leer los contactos guardados. No se ha cambiado nada. Inténtalo de nuevo.",
    "No se pudo crear la copia de seguridad. No se ha cambiado nada. Inténtalo de nuevo.",
    "No se pudieron guardar los contactos. Antes se hizo una copia de seguridad. Inténtalo de nuevo.",
    "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada. Inténtalo de nuevo.",
    "Otra operación está guardando contactos. Inténtalo de nuevo."
  ])("shows the backend message \"%s\" as it is", async (message) => {
    confirmNameMerge.mockRejectedValue(message);
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await screen.findByText(message)).toBeInTheDocument();
  });

  it("shows a Spanish fallback instead of an unknown backend message", async () => {
    confirmNameMerge.mockRejectedValue("contacts metadata is invalid");
    renderSection();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Unir" }));

    expect(await screen.findByText("No se pudieron unir los contactos. Inténtalo de nuevo.")).toBeInTheDocument();
    expect(screen.queryByText("contacts metadata is invalid")).not.toBeInTheDocument();
  });

  it("keeps the focus on the button and ignores a second click while it searches", async () => {
    previewNameMerge.mockReturnValue(new Promise(() => undefined));
    renderSection();
    const trigger = screen.getByRole("button", { name: "Unir por nombre, servicio y departamento" });
    trigger.focus();

    fireEvent.click(trigger);
    fireEvent.click(trigger);

    expect(await screen.findByText("Buscando contactos que unir…")).toBeInTheDocument();
    expect(trigger).toHaveFocus();
    expect(trigger).not.toBeDisabled();
    expect(trigger).toHaveAttribute("aria-disabled", "true");
    expect(previewNameMerge).toHaveBeenCalledTimes(1);
  });

  it("puts focus on Cancelar and cancels with Escape without merging", async () => {
    renderSection();

    const dialog = await openDialog();
    expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveFocus();
    fireEvent(dialog, new Event("cancel", { cancelable: true }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(confirmNameMerge).not.toHaveBeenCalled();
  });

  it("returns focus to the button after cancelling", async () => {
    renderSection();
    const trigger = screen.getByRole("button", { name: "Unir por nombre, servicio y departamento" });
    trigger.focus();

    const dialog = await openDialog();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));

    await waitFor(() => expect(trigger).toHaveFocus());
  });
});
