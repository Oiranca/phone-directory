import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { IMPORT_BACKUP_NOTICE_TIMEOUT_MS, ImportBackupNotice } from "./ImportBackupNotice";

const renderNotice = () => {
  const onDismiss = vi.fn();
  const onShowRecovery = vi.fn();
  const returnFocusRef = createRef<HTMLButtonElement>();
  const view = render(
    <>
      <button ref={returnFocusRef} type="button">Importar</button>
      <ImportBackupNotice backupDirectoryPath="/tmp/backups" onDismiss={onDismiss} onShowRecovery={onShowRecovery} returnFocusRef={returnFocusRef} />
    </>
  );
  return { ...view, onDismiss, onShowRecovery, returnFocusRef };
};

const advance = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("ImportBackupNotice", () => {
  it("is a labelled region, not a live region", () => {
    renderNotice();

    expect(screen.getByRole("region", { name: "Copia de seguridad de la importación" })).toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("closes itself after 15 seconds", () => {
    const { onDismiss } = renderNotice();

    advance(IMPORT_BACKUP_NOTICE_TIMEOUT_MS - 1);
    expect(onDismiss).not.toHaveBeenCalled();
    advance(1);

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("closes with the Cerrar button", () => {
    const { onDismiss } = renderNotice();

    fireEvent.click(screen.getByRole("button", { name: "Cerrar" }));

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("holds the countdown while the pointer is over it and restarts it afterwards", () => {
    const { onDismiss } = renderNotice();
    const region = screen.getByRole("region");

    advance(10_000);
    fireEvent.mouseEnter(region);
    advance(60_000);
    expect(onDismiss).not.toHaveBeenCalled();

    fireEvent.mouseLeave(region);
    advance(IMPORT_BACKUP_NOTICE_TIMEOUT_MS - 1);
    expect(onDismiss).not.toHaveBeenCalled();
    advance(1);

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("holds the countdown while focus is inside and keeps it when focus moves between its own controls", () => {
    const { onDismiss } = renderNotice();
    const close = screen.getByRole("button", { name: "Cerrar" });
    const recovery = screen.getByRole("button", { name: "Ver cómo recuperar la copia" });

    act(() => close.focus());
    advance(30_000);
    act(() => recovery.focus());
    advance(30_000);
    expect(onDismiss).not.toHaveBeenCalled();

    act(() => recovery.blur());
    advance(IMPORT_BACKUP_NOTICE_TIMEOUT_MS);

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("moves focus to the return target when it closes while focus is inside", () => {
    const { returnFocusRef } = renderNotice();
    const close = screen.getByRole("button", { name: "Cerrar" });
    act(() => close.focus());

    fireEvent.click(close);

    expect(returnFocusRef.current).toHaveFocus();
  });

  it("does not take focus when it closes while focus is elsewhere", () => {
    const { returnFocusRef } = renderNotice();
    const outside = document.createElement("button");
    document.body.append(outside);
    outside.focus();

    advance(IMPORT_BACKUP_NOTICE_TIMEOUT_MS);

    expect(returnFocusRef.current).not.toHaveFocus();
    outside.remove();
  });

  it("cancels the countdown when it unmounts", () => {
    const { onDismiss, unmount } = renderNotice();

    unmount();
    advance(IMPORT_BACKUP_NOTICE_TIMEOUT_MS * 2);

    expect(onDismiss).not.toHaveBeenCalled();
  });

  it("offers the recovery instructions", () => {
    const { onShowRecovery } = renderNotice();

    fireEvent.click(screen.getByRole("button", { name: "Ver cómo recuperar la copia" }));

    expect(onShowRecovery).toHaveBeenCalledTimes(1);
  });
});
