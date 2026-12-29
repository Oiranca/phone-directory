import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DirectoryUpdatePrompt } from "./DirectoryUpdatePrompt";
import { ToastProvider } from "./ToastRegion";
import { useAppStore } from "../../store/useAppStore";
import * as api from "../../services/directory-update-api";

vi.mock("../../services/directory-update-api", () => ({
  previewDirectoryUpdate: vi.fn(),
  confirmDirectoryUpdate: vi.fn(),
  cancelDirectoryUpdate: vi.fn()
}));

const contactsPreview = (currentRecordCount: number | null = 40) => ({
  release: "r1",
  preview: { importToken: "token-1", fileName: "directory.json", detectedType: "contacts", recordCount: 42, currentRecordCount }
}) as const;

const importResult = { contacts: { records: [] }, settings: { editorName: "x" } };

const renderPrompt = (release: string | null = "r1") => {
  const handlers = { onDefer: vi.fn(), onSkip: vi.fn(), onApplied: vi.fn() };
  render(
    <ToastProvider>
      <DirectoryUpdatePrompt release={release} {...handlers} />
    </ToastProvider>
  );
  return handlers;
};

const openReview = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
  await screen.findByText(/Se sustituirá el directorio actual/);
  // The review text appears when `staged` is set; `isBusy` is cleared by a later
  // render, and while it is set the dialog shows a busy state instead of the
  // button. Waiting for the enabled button removes that race.
  await waitFor(() => expect(screen.getByRole("button", { name: "Aplicar actualización" })).toBeEnabled());
};

describe("DirectoryUpdatePrompt", () => {
  const initialize = vi.fn();

  beforeEach(() => {
    vi.mocked(api.previewDirectoryUpdate).mockResolvedValue(contactsPreview());
    vi.mocked(api.confirmDirectoryUpdate).mockResolvedValue({ kind: "contacts-import", result: importResult } as never);
    vi.mocked(api.cancelDirectoryUpdate).mockResolvedValue(undefined);
    useAppStore.setState({ initialize } as never);
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("shows nothing when no release is waiting", () => {
    renderPrompt(null);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("tells the user when a deferred release will be offered again", () => {
    renderPrompt();
    expect(screen.getByText(/volveremos a avisarte en unas 12 horas/)).toBeInTheDocument();
  });

  it("defers without staging anything", () => {
    const { onDefer } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Más tarde" }));
    expect(onDefer).toHaveBeenCalledTimes(1);
    expect(api.previewDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("skips the version without staging anything", () => {
    const { onSkip } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Omitir esta versión" }));
    expect(onSkip).toHaveBeenCalledTimes(1);
    expect(api.previewDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("says the current directory is replaced, with both counts, before anything is applied", async () => {
    renderPrompt();
    await openReview();
    expect(screen.getByText(
      "Se sustituirá el directorio actual (40 contactos) por el publicado (42 contactos). Los cambios hechos en este equipo se perderán. Antes se guardará una copia de seguridad."
    )).toBeInTheDocument();
    expect(api.confirmDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("omits the current count when it is unknown", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockResolvedValue(contactsPreview(null));
    renderPrompt();
    await openReview();
    expect(screen.getByText(/^Se sustituirá el directorio actual por el publicado \(42 contactos\)\./)).toBeInTheDocument();
  });

  it("moves focus into the review dialog when it replaces the first one", async () => {
    renderPrompt();
    await openReview();
    const review = screen.getByRole("dialog", { name: "Revisar actualización del directorio" });
    expect(review).toContainElement(document.activeElement as HTMLElement);
    expect(within(review).getByRole("button", { name: "Más tarde" })).toHaveFocus();
  });

  it("applies the release the preview named and reloads the app data", async () => {
    const { onApplied } = renderPrompt();
    await openReview();
    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));
    await waitFor(() => expect(onApplied).toHaveBeenCalledWith(true));
    expect(api.confirmDirectoryUpdate).toHaveBeenCalledWith("r1", "token-1");
    expect(initialize).toHaveBeenCalledWith(importResult);
  });

  it("shows the busy message only while the update is being applied", async () => {
    let finish: (value: never) => void = () => {};
    vi.mocked(api.confirmDirectoryUpdate).mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    renderPrompt();
    await openReview();
    expect(screen.queryByText("Aplicando la actualización…")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));
    expect(await screen.findByText("Aplicando la actualización…")).toBeInTheDocument();
    finish({ kind: "contacts-import", result: importResult } as never);
    await waitFor(() => expect(screen.queryByText("Aplicando la actualización…")).not.toBeInTheDocument());
  });

  it("cancelling the review discards the staged import and defers without applying", async () => {
    const { onDefer, onApplied } = renderPrompt();
    await openReview();

    fireEvent.click(screen.getByRole("button", { name: "Más tarde" }));
    expect(api.cancelDirectoryUpdate).toHaveBeenCalledWith("token-1");
    expect(onDefer).toHaveBeenCalledTimes(1);
    expect(onApplied).not.toHaveBeenCalled();
    expect(api.confirmDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("keeps the staged review open when the backdrop is clicked", async () => {
    const { onDefer } = renderPrompt();
    await openReview();

    const dialog = screen.getByRole("dialog");
    dialog.getBoundingClientRect = () => ({ left: 100, right: 500, top: 100, bottom: 400, width: 400, height: 300, x: 100, y: 100, toJSON: () => ({}) });
    fireEvent.mouseDown(dialog, { clientX: 10, clientY: 10 });
    fireEvent.click(dialog, { clientX: 10, clientY: 10 });

    expect(screen.getByRole("dialog")).toBeVisible();
    expect(api.cancelDirectoryUpdate).not.toHaveBeenCalled();
    expect(onDefer).not.toHaveBeenCalled();
  });

  it("a failed apply shows the backend reason without claiming the data is untouched, and offers a retry", async () => {
    vi.mocked(api.confirmDirectoryUpdate).mockRejectedValue("No se pudo importar el archivo y los buscas pueden haber quedado incompletos. Avisa a informática.");
    const { onApplied, onDefer } = renderPrompt();
    await openReview();
    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("No se pudo importar el archivo y los buscas pueden haber quedado incompletos. Avisa a informática.");
    expect(alert).not.toHaveTextContent("no han cambiado");
    expect(onApplied).not.toHaveBeenCalled();
    expect(onDefer).not.toHaveBeenCalled();
    expect(initialize).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await screen.findByText(/Se sustituirá el directorio actual/);
    expect(api.previewDirectoryUpdate).toHaveBeenCalledTimes(2);
  });

  it("hides internal English errors behind a generic apply failure", async () => {
    vi.mocked(api.confirmDirectoryUpdate).mockRejectedValue("contact write lock failed");
    renderPrompt();
    await openReview();
    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/^No se pudo aplicar la actualización\.$/);
  });

  it("reloads the data and warns when the release was imported but could not be recorded", async () => {
    vi.mocked(api.confirmDirectoryUpdate).mockResolvedValue({
      kind: "contacts-import", result: importResult, recordFailed: true
    } as never);
    const { onApplied } = renderPrompt();
    await openReview();
    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));

    await waitFor(() => expect(onApplied).toHaveBeenCalledWith(false));
    expect(initialize).toHaveBeenCalledWith(importResult);
    expect(await screen.findByText(/no se pudo registrar la versión/)).toBeInTheDocument();
  });

  it("puts focus on Reintentar after a rejected preview instead of dropping it to the page", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockRejectedValue("El archivo publicado cambió mientras se preparaba la actualización. Inténtalo de nuevo.");
    renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    await waitFor(() => expect(retry).toHaveFocus());
  });

  it("names the combined counts of the current directory in the replacement warning", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockResolvedValue({
      release: "r1",
      preview: {
        importToken: "token-2", fileName: "d.json", detectedType: "combined", recordCount: 42,
        beeperRecordCount: 3, importedBeeperRecordCount: 2, teamCount: 0, currentRecordCount: 40, currentBeeperRecordCount: 7
      }
    } as never);
    renderPrompt();
    await openReview();
    expect(screen.getByText(/el directorio actual \(40 contactos y 7 buscas\) por el publicado \(42 contactos y 5 buscas\)/)).toBeInTheDocument();
  });

  it("discards the staged import when the release goes away while the review is open", async () => {
    const handlers = { onDefer: vi.fn(), onSkip: vi.fn(), onApplied: vi.fn() };
    const { rerender } = render(<ToastProvider><DirectoryUpdatePrompt release="r1" {...handlers} /></ToastProvider>);
    await openReview();
    rerender(<ToastProvider><DirectoryUpdatePrompt release={null} {...handlers} /></ToastProvider>);
    expect(api.cancelDirectoryUpdate).toHaveBeenCalledWith("token-1");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("a refused preview shows the backend reason, stays open and still allows skipping", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockRejectedValue("El archivo publicado no contiene un directorio y no se puede aplicar. No se ha cambiado nada.");
    const { onDefer, onSkip } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("El archivo publicado no contiene un directorio");
    expect(onDefer).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Omitir esta versión" }));
    expect(onSkip).toHaveBeenCalledTimes(1);
  });

  it("discards a staged preview that is not a directory", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockResolvedValue({
      release: "r1",
      preview: { importToken: "token-9", fileName: "s.json", detectedType: "settings" }
    } as never);
    renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(api.cancelDirectoryUpdate).toHaveBeenCalledWith("token-9");
  });
});
