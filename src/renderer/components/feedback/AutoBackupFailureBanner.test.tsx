import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAppStore } from "../../store/useAppStore";
import { AutoBackupFailureBanner } from "./AutoBackupFailureBanner";
import { ToastProvider } from "./ToastRegion";

const FAILURE = { message: "No hay espacio suficiente en el disco.", failedAt: "2026-12-01T10:00:00.000Z" };

const renderBanner = () =>
  render(
    <ToastProvider>
      <AutoBackupFailureBanner />
    </ToastProvider>
  );

beforeEach(() => {
  useAppStore.setState({ autoBackupFailure: null });
  Object.defineProperty(window, "hospitalDirectory", {
    configurable: true,
    value: {
      createBackup: vi.fn().mockResolvedValue(undefined),
      listBackups: vi.fn().mockResolvedValue([])
    }
  });
});

afterEach(cleanup);

describe("AutoBackupFailureBanner", () => {
  it("renders nothing while no automatic backup has failed", () => {
    renderBanner();

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(window.hospitalDirectory.listBackups).not.toHaveBeenCalled();
  });

  it("states the problem, the reason and the next step, and says when it will go away", () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("La copia de seguridad automática ha fallado");
    expect(alert).toHaveTextContent("No hay espacio suficiente en el disco.");
    expect(alert).toHaveTextContent("Libera espacio o revisa los permisos de la carpeta de copias");
    expect(alert).toHaveTextContent("Este aviso desaparece cuando se cree una copia correctamente.");
    expect(screen.getByRole("button", { name: "Crear copia ahora" })).toBeInTheDocument();
  });

  it("shows only the next step when the failure carries no readable reason", () => {
    useAppStore.setState({ autoBackupFailure: { message: "", failedAt: FAILURE.failedAt } });

    renderBanner();

    expect(screen.getByRole("alert").querySelectorAll("p")).toHaveLength(3);
  });

  it("creates a backup, clears the failure and confirms with a toast", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    fireEvent.click(screen.getByRole("button", { name: "Crear copia ahora" }));

    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
    expect(window.hospitalDirectory.createBackup).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("alert", { name: /copia de seguridad automática/i })).not.toBeInTheDocument();
    expect(await screen.findByText("Copia de seguridad creada.")).toBeInTheDocument();
  });

  it("keeps the notice and explains the failure when the backup cannot be created now", async () => {
    window.hospitalDirectory.createBackup = vi.fn().mockRejectedValue(new Error("El disco está lleno."));
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    fireEvent.click(screen.getByRole("button", { name: "Crear copia ahora" }));

    expect(await screen.findByText("No se pudo crear la copia ahora. El disco está lleno.")).toBeInTheDocument();
    expect(useAppStore.getState().autoBackupFailure).toEqual(FAILURE);
    expect(screen.getByRole("button", { name: "Crear copia ahora" })).toBeEnabled();
  });

  it("disables the action while the backup is being created", async () => {
    let finish!: () => void;
    window.hospitalDirectory.createBackup = vi.fn().mockReturnValue(new Promise<void>((resolve) => { finish = resolve; }));
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    fireEvent.click(screen.getByRole("button", { name: "Crear copia ahora" }));

    expect(await screen.findByRole("button", { name: "Creando copia…" })).toBeDisabled();
    finish();
    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
  });

  it("clears itself when a backup newer than the failure exists", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue([
      { fileName: "old.json", createdAt: "2026-11-30T10:00:00.000Z", sizeBytes: 1 },
      { fileName: "new.json", createdAt: "2026-12-01T10:30:00.000Z", sizeBytes: 1 }
    ]);
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
  });

  it("stays when every existing backup is older than the failure", async () => {
    window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue([
      { fileName: "old.json", createdAt: "2026-11-30T10:00:00.000Z", sizeBytes: 1 }
    ]);
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    await waitFor(() => expect(window.hospitalDirectory.listBackups).toHaveBeenCalled());
    expect(useAppStore.getState().autoBackupFailure).toEqual(FAILURE);
  });
});
