import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DirectoryUpdatePrompt } from "./DirectoryUpdatePrompt";
import { ToastProvider } from "./ToastRegion";
import { useAppStore } from "../../store/useAppStore";
import * as api from "../../services/directory-update-api";

vi.mock("../../services/directory-update-api", () => ({
  previewDirectoryUpdate: vi.fn(),
  confirmDirectoryUpdate: vi.fn()
}));

const preview = {
  release: "r1",
  preview: { importToken: "token-1", fileName: "directory.json", detectedType: "contacts", recordCount: 42, currentRecordCount: 40 }
} as const;

const importResult = { contacts: { records: [] }, settings: { editorName: "x" } };

const renderPrompt = (release: string | null = "r1") => {
  const handlers = { onDefer: vi.fn(), onApplied: vi.fn() };
  render(
    <ToastProvider>
      <DirectoryUpdatePrompt release={release} {...handlers} />
    </ToastProvider>
  );
  return handlers;
};

describe("DirectoryUpdatePrompt", () => {
  const initialize = vi.fn();

  beforeEach(() => {
    vi.mocked(api.previewDirectoryUpdate).mockResolvedValue(preview);
    vi.mocked(api.confirmDirectoryUpdate).mockResolvedValue({ kind: "contacts-import", result: importResult } as never);
    useAppStore.setState({ initialize } as never);
    Object.defineProperty(window, "hospitalDirectory", {
      configurable: true,
      value: { cancelJsonImport: vi.fn().mockResolvedValue(undefined) }
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("shows nothing when no release is waiting", () => {
    renderPrompt(null);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("defers without staging anything", () => {
    const { onDefer } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Más tarde" }));
    expect(onDefer).toHaveBeenCalledTimes(1);
    expect(api.previewDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("previews, then applies the release the preview named and reloads the app data", async () => {
    const { onApplied } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));

    expect(await screen.findByText(/directory\.json: 42 contactos/)).toBeInTheDocument();
    expect(api.confirmDirectoryUpdate).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));
    await waitFor(() => expect(onApplied).toHaveBeenCalledTimes(1));
    expect(api.confirmDirectoryUpdate).toHaveBeenCalledWith("r1", "token-1");
    expect(initialize).toHaveBeenCalledWith(importResult);
  });

  it("cancelling the preview discards the staged import and defers without applying", async () => {
    const { onDefer, onApplied } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
    await screen.findByText(/directory\.json: 42 contactos/);

    fireEvent.click(screen.getByRole("button", { name: "Más tarde" }));
    expect(window.hospitalDirectory.cancelJsonImport).toHaveBeenCalledWith("token-1");
    expect(onDefer).toHaveBeenCalledTimes(1);
    expect(onApplied).not.toHaveBeenCalled();
    expect(api.confirmDirectoryUpdate).not.toHaveBeenCalled();
  });

  it("a failed apply defers and never reports the release as applied", async () => {
    vi.mocked(api.confirmDirectoryUpdate).mockRejectedValue(new Error("boom"));
    const { onDefer, onApplied } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
    await screen.findByText(/directory\.json: 42 contactos/);

    fireEvent.click(screen.getByRole("button", { name: "Aplicar actualización" }));
    await waitFor(() => expect(onDefer).toHaveBeenCalledTimes(1));
    expect(onApplied).not.toHaveBeenCalled();
    expect(initialize).not.toHaveBeenCalled();
  });

  it("a failed preview defers instead of leaving the prompt stuck", async () => {
    vi.mocked(api.previewDirectoryUpdate).mockRejectedValue(new Error("not available"));
    const { onDefer } = renderPrompt();
    fireEvent.click(screen.getByRole("button", { name: "Revisar actualización" }));
    await waitFor(() => expect(onDefer).toHaveBeenCalledTimes(1));
  });
});
