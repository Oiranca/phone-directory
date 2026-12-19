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

  it("tells the user when the release will be offered again", () => {
    renderPrompt();
    expect(screen.getByText(/te avisaremos de nuevo la próxima vez que abras la aplicación/)).toBeInTheDocument();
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
    await waitFor(() => expect(onApplied).toHaveBeenCalledTimes(1));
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

  it("a failed apply says the data is unchanged and offers a retry that previews again", async () => {
    vi.mocked(api.confirmDirectoryUpdate).mockRejectedValue("boom");
    const { onApplied, onDefer } = renderPrompt();
    await openReview();
    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("No se pudo aplicar la actualización. Tus datos no han cambiado.");
    expect(onApplied).not.toHaveBeenCalled();
    expect(onDefer).not.toHaveBeenCalled();
    expect(initialize).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await screen.findByText(/Se sustituirá el directorio actual/);
    expect(api.previewDirectoryUpdate).toHaveBeenCalledTimes(2);
  });

  it("a refused preview shows the backend reason, stays open and still allows skipping", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockRejectedValue("El archivo publicado no contiene un directorio y no se puede aplicar.");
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
