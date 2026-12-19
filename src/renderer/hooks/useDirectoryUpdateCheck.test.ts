import { StrictMode } from "react";
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../services/directory-update-api";
import { useDirectoryUpdateStatus } from "../store/useDirectoryUpdateStatus";
import {
  CHECK_INTERVAL_MS,
  RESUME_GAP_MS,
  TICK_MS,
  isCheckDue,
  nextPrompted,
  useDirectoryUpdateCheck
} from "./useDirectoryUpdateCheck";

vi.mock("../services/directory-update-api", () => ({
  checkDirectoryUpdate: vi.fn(),
  deferDirectoryUpdate: vi.fn().mockResolvedValue(undefined),
  skipDirectoryUpdate: vi.fn().mockResolvedValue(undefined)
}));

describe("isCheckDue", () => {
  it("is due at startup before any check has run", () => {
    expect(isCheckDue({ now: 10, lastTick: 10, lastCheck: null })).toBe(true);
  });

  it("is quiet between checks", () => {
    expect(isCheckDue({ now: TICK_MS, lastTick: 0, lastCheck: 0 })).toBe(false);
  });

  it("is due when twelve hours have passed", () => {
    expect(isCheckDue({ now: CHECK_INTERVAL_MS, lastTick: CHECK_INTERVAL_MS - TICK_MS, lastCheck: 0 })).toBe(true);
  });

  it("is due after a gap that only a sleeping machine produces", () => {
    expect(isCheckDue({ now: RESUME_GAP_MS + 1, lastTick: 0, lastCheck: 0 })).toBe(true);
    expect(isCheckDue({ now: RESUME_GAP_MS, lastTick: 0, lastCheck: 0 })).toBe(false);
  });
});

describe("nextPrompted", () => {
  it("prompts for an available release", () => {
    expect(nextPrompted(null, { status: "available", release: "r1" })).toBe("r1");
  });

  it.each([
    { status: "up-to-date", release: "r1" },
    { status: "deferred", release: "r1" },
    { status: "skipped", release: "r1" },
    { status: "not-configured" }
  ] as const)("closes the prompt for %o", (result) => {
    expect(nextPrompted("r1", result)).toBeNull();
  });

  it("keeps an open prompt when the source is unreachable", () => {
    expect(nextPrompted("r1", { status: "unavailable" })).toBe("r1");
    expect(nextPrompted(null, { status: "unavailable" })).toBeNull();
  });
});

describe("useDirectoryUpdateCheck", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.mocked(api.deferDirectoryUpdate).mockClear();
    vi.mocked(api.skipDirectoryUpdate).mockClear();
    useDirectoryUpdateStatus.setState({ lastCheck: null });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const available = { status: "available", release: "abc" } as const;

  it("checks at startup, reports the release and records the result for the settings page", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(check).toHaveBeenCalledTimes(1);
    expect(result.current.release).toBe("abc");
    expect(useDirectoryUpdateStatus.getState().lastCheck?.result).toEqual(available);
  });

  it("does not check when disabled", async () => {
    const check = vi.fn();
    renderHook(() => useDirectoryUpdateCheck(false, check));
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(check).not.toHaveBeenCalled();
  });

  it("checks again after twelve hours and not before", async () => {
    const check = vi.fn().mockResolvedValue({ status: "up-to-date", release: "abc" });
    renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS - 2 * TICK_MS); });
    expect(check).toHaveBeenCalledTimes(1);
    await act(async () => { vi.advanceTimersByTime(2 * TICK_MS); });
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("checks after the clock jumps forward as it does on resume", async () => {
    const check = vi.fn().mockResolvedValue({ status: "not-configured" });
    renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    vi.setSystemTime(Date.now() + RESUME_GAP_MS + TICK_MS);
    await act(async () => { vi.advanceTimersByTime(TICK_MS); });
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("does not lose a resume that happens while a check is still running", async () => {
    let finish: (value: api.DirectoryUpdateCheck) => void = () => {};
    const check = vi.fn()
      .mockReturnValueOnce(new Promise<api.DirectoryUpdateCheck>((resolve) => { finish = resolve; }))
      .mockResolvedValue({ status: "not-configured" });
    renderHook(() => useDirectoryUpdateCheck(true, check));
    vi.setSystemTime(Date.now() + RESUME_GAP_MS + TICK_MS);
    await act(async () => { vi.advanceTimersByTime(TICK_MS); });
    expect(check).toHaveBeenCalledTimes(1);

    await act(async () => { finish({ status: "not-configured" }); });
    await act(async () => { vi.advanceTimersByTime(TICK_MS); });
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("checks now when asked, for example after the update source changed", async () => {
    const check = vi.fn().mockResolvedValue({ status: "not-configured" });
    renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    await act(async () => { useDirectoryUpdateStatus.getState().checkNow(); });
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("closes the prompt once the release is applied elsewhere", async () => {
    const check = vi.fn()
      .mockResolvedValueOnce(available)
      .mockResolvedValueOnce({ status: "up-to-date", release: "abc" });
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(result.current.release).toBe("abc");
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current.release).toBeNull();
  });

  it("keeps the open prompt when a later check cannot reach the source", async () => {
    const check = vi.fn()
      .mockResolvedValueOnce(available)
      .mockResolvedValueOnce({ status: "unavailable" });
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current.release).toBe("abc");
  });

  it("survives a failed check and retries at the next scheduled one", async () => {
    const check = vi.fn().mockRejectedValueOnce(new Error("unreachable")).mockResolvedValueOnce(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(result.current.release).toBeNull();
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current.release).toBe("abc");
  });

  it("persists a deferral until twelve hours after the last check and hides the prompt", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    const checkedAt = Date.now();

    act(() => result.current.defer());
    expect(result.current.release).toBeNull();
    expect(api.deferDirectoryUpdate).toHaveBeenCalledWith("abc", checkedAt + CHECK_INTERVAL_MS);
  });

  it("shows a deferred release again at the next twelve-hour check once the backend stops hiding it", async () => {
    const check = vi.fn()
      .mockResolvedValueOnce(available)
      .mockResolvedValueOnce({ status: "deferred", release: "abc" })
      .mockResolvedValueOnce(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    act(() => result.current.defer());

    vi.setSystemTime(Date.now() + RESUME_GAP_MS + TICK_MS);
    await act(async () => { vi.advanceTimersByTime(TICK_MS); });
    expect(result.current.release).toBeNull();

    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current.release).toBe("abc");
  });

  it("shows a deferred release again when the machine sleeps past twelve hours", async () => {
    const check = vi.fn()
      .mockResolvedValueOnce(available)
      .mockResolvedValueOnce(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    act(() => result.current.defer());
    expect(result.current.release).toBeNull();

    vi.setSystemTime(Date.now() + CHECK_INTERVAL_MS + 10 * TICK_MS);
    await act(async () => { vi.advanceTimersByTime(TICK_MS); });
    expect(result.current.release).toBe("abc");
  });

  it("persists a skip and hides the prompt", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});

    act(() => result.current.skip());
    expect(result.current.release).toBeNull();
    expect(api.skipDirectoryUpdate).toHaveBeenCalledWith("abc");
  });

  it("still runs its startup check under React.StrictMode's double mount", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check), { wrapper: StrictMode });
    await act(async () => {});
    expect(check).toHaveBeenCalledTimes(2);
    expect(result.current.release).toBe("abc");
  });

  it("updates the Settings status line when the user defers, skips or applies", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});

    act(() => result.current.defer());
    expect(useDirectoryUpdateStatus.getState().lastCheck?.result).toEqual({ status: "deferred", release: "abc" });

    await act(async () => { useDirectoryUpdateStatus.getState().checkNow(); });
    act(() => result.current.skip());
    expect(useDirectoryUpdateStatus.getState().lastCheck?.result).toEqual({ status: "skipped", release: "abc" });

    await act(async () => { useDirectoryUpdateStatus.getState().checkNow(); });
    act(() => result.current.markApplied());
    expect(useDirectoryUpdateStatus.getState().lastCheck?.result).toEqual({ status: "up-to-date", release: "abc" });
  });

  it("does not say up to date when the release was imported but could not be recorded", async () => {
    const check = vi.fn().mockResolvedValue(available);
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    act(() => result.current.markApplied(false));
    expect(useDirectoryUpdateStatus.getState().lastCheck?.result).toEqual({ status: "available", release: "abc" });
  });

  it("queues one more check when asked while a check is running", async () => {
    let finish: (value: api.DirectoryUpdateCheck) => void = () => {};
    const check = vi.fn()
      .mockReturnValueOnce(new Promise<api.DirectoryUpdateCheck>((resolve) => { finish = resolve; }))
      .mockResolvedValue({ status: "not-configured" });
    renderHook(() => useDirectoryUpdateCheck(true, check));
    act(() => { useDirectoryUpdateStatus.getState().checkNow(); useDirectoryUpdateStatus.getState().checkNow(); });
    expect(check).toHaveBeenCalledTimes(1);

    await act(async () => { finish({ status: "not-configured" }); });
    expect(check).toHaveBeenCalledTimes(2);
  });
});
