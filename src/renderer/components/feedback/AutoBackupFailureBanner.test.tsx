import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BACKUP_RECHECK_INTERVAL_MS } from "./AutoBackupFailureBanner";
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

  it("is a labelled region with a heading, not an alert, once the backup list has been checked", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    const region = await screen.findByRole("region", { name: "La copia de seguridad automática ha fallado" });
    expect(region.querySelector("h3")).toHaveTextContent("La copia de seguridad automática ha fallado");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("renders nothing until the backup list has been checked, so a resolved failure never flashes", async () => {
    let resolveList!: (value: unknown[]) => void;
    window.hospitalDirectory.listBackups = vi.fn().mockReturnValue(new Promise((resolve) => { resolveList = resolve; }));
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    expect(screen.queryByRole("region", { name: /copia de seguridad automática/ })).not.toBeInTheDocument();
    resolveList([{ fileName: "new.json", createdAt: "2026-12-01T10:30:00.000Z", sizeBytes: 1 }]);
    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
    expect(screen.queryByRole("region", { name: /copia de seguridad automática/ })).not.toBeInTheDocument();
  });

  it("states the problem, the reason and the next step, and says when it will go away", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });

    renderBanner();

    const alert = await screen.findByRole("region", { name: /copia de seguridad automática/ });
    expect(alert).toHaveTextContent("La copia de seguridad automática ha fallado");
    expect(alert).toHaveTextContent("No hay espacio suficiente en el disco.");
    expect(alert).toHaveTextContent("Libera espacio o revisa los permisos de la carpeta de copias");
    expect(alert).toHaveTextContent("Este aviso desaparece cuando se cree una copia correctamente.");
    expect(screen.getByRole("button", { name: "Crear copia ahora" })).toBeInTheDocument();
  });

  it("shows only the next step when the failure carries no readable reason", async () => {
    useAppStore.setState({ autoBackupFailure: { message: "", failedAt: FAILURE.failedAt } });

    renderBanner();

    expect((await screen.findByRole("region", { name: /copia de seguridad automática/ })).querySelectorAll("p")).toHaveLength(2);
  });

  it("creates a backup, clears the failure and confirms with a toast", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    fireEvent.click(await screen.findByRole("button", { name: "Crear copia ahora" }));

    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
    expect(window.hospitalDirectory.createBackup).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("region", { name: /copia de seguridad automática/ })).not.toBeInTheDocument();
    expect(await screen.findByText("Copia de seguridad creada.")).toBeInTheDocument();
  });

  it("moves focus to the manual backup button before the notice goes away", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });
    render(
      <ToastProvider>
        <button type="button" id="settings-create-backup">Crear copia de seguridad</button>
        <AutoBackupFailureBanner />
      </ToastProvider>
    );

    fireEvent.click(await screen.findByRole("button", { name: "Crear copia ahora" }));

    await waitFor(() => expect(useAppStore.getState().autoBackupFailure).toBeNull());
    expect(screen.getByRole("button", { name: "Crear copia de seguridad" })).toHaveFocus();
  });

  it("keeps the notice and explains the failure when the backup cannot be created now", async () => {
    window.hospitalDirectory.createBackup = vi.fn().mockRejectedValue(new Error("El disco está lleno."));
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    fireEvent.click(await screen.findByRole("button", { name: "Crear copia ahora" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("No se pudo crear la copia ahora. El disco está lleno.");
    expect(useAppStore.getState().autoBackupFailure).toEqual(FAILURE);
    expect(screen.getByRole("button", { name: "Crear copia ahora" })).toBeEnabled();
  });

  it("keeps focus on the action while the backup is being created", async () => {
    let finish!: () => void;
    window.hospitalDirectory.createBackup = vi.fn().mockReturnValue(new Promise<void>((resolve) => { finish = resolve; }));
    useAppStore.setState({ autoBackupFailure: FAILURE });
    renderBanner();

    const button = await screen.findByRole("button", { name: "Crear copia ahora" });
    button.focus();
    fireEvent.click(button);

    const busy = await screen.findByRole("button", { name: "Creando copia…" });
    expect(busy).toHaveAttribute("aria-disabled", "true");
    expect(busy).toHaveFocus();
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

    expect(await screen.findByRole("region", { name: /copia de seguridad automática/ })).toBeInTheDocument();
    expect(useAppStore.getState().autoBackupFailure).toEqual(FAILURE);
  });

  describe("while it stays on screen", () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    it("clears itself when a later automatic backup appears in the list", async () => {
      window.hospitalDirectory.listBackups = vi.fn()
        .mockResolvedValueOnce([])
        .mockResolvedValue([{ fileName: "auto-backup-new.json", createdAt: "2026-12-01T10:30:00.000Z", sizeBytes: 1 }]);
      useAppStore.setState({ autoBackupFailure: FAILURE });
      renderBanner();
      await act(async () => { await vi.advanceTimersByTimeAsync(0); });
      expect(screen.getByRole("region", { name: /copia de seguridad automática/ })).toBeInTheDocument();

      await act(async () => { await vi.advanceTimersByTimeAsync(BACKUP_RECHECK_INTERVAL_MS); });

      expect(useAppStore.getState().autoBackupFailure).toBeNull();
    });

    it("does not count a backup made within a second of the failure as newer", async () => {
      window.hospitalDirectory.listBackups = vi.fn().mockResolvedValue([
        { fileName: "contacts-edge.json", createdAt: "2026-12-01T10:00:00.500Z", sizeBytes: 1 }
      ]);
      useAppStore.setState({ autoBackupFailure: FAILURE });
      renderBanner();

      await act(async () => { await vi.advanceTimersByTimeAsync(BACKUP_RECHECK_INTERVAL_MS * 2); });

      expect(useAppStore.getState().autoBackupFailure).toEqual(FAILURE);
    });

    it("stops checking when it unmounts", async () => {
      useAppStore.setState({ autoBackupFailure: FAILURE });
      const { unmount } = renderBanner();
      await act(async () => { await vi.advanceTimersByTimeAsync(0); });
      const calls = vi.mocked(window.hospitalDirectory.listBackups).mock.calls.length;

      unmount();
      await act(async () => { await vi.advanceTimersByTimeAsync(BACKUP_RECHECK_INTERVAL_MS * 3); });

      expect(vi.mocked(window.hospitalDirectory.listBackups).mock.calls.length).toBe(calls);
    });
  });

  it("tells the backup card to refresh its last-backup line after a successful retry", async () => {
    useAppStore.setState({ autoBackupFailure: FAILURE });
    const before = useAppStore.getState().backupsRevision;
    renderBanner();

    fireEvent.click(await screen.findByRole("button", { name: "Crear copia ahora" }));

    await waitFor(() => expect(useAppStore.getState().backupsRevision).toBe(before + 1));
  });
});
