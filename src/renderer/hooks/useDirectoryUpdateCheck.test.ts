import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  CHECK_INTERVAL_MS,
  RESUME_GAP_MS,
  TICK_MS,
  dueCheckReason,
  useDirectoryUpdateCheck
} from "./useDirectoryUpdateCheck";

describe("dueCheckReason", () => {
  it("checks at startup before any check has run", () => {
    expect(dueCheckReason({ now: 10, lastTick: 10, lastCheck: null })).toBe("startup");
  });

  it("stays quiet between checks", () => {
    expect(dueCheckReason({ now: TICK_MS, lastTick: 0, lastCheck: 0 })).toBeNull();
  });

  it("checks when twelve hours have passed", () => {
    expect(dueCheckReason({ now: CHECK_INTERVAL_MS, lastTick: CHECK_INTERVAL_MS - TICK_MS, lastCheck: 0 })).toBe("interval");
  });

  it("checks after a gap that only a sleeping machine produces", () => {
    expect(dueCheckReason({ now: RESUME_GAP_MS + 1, lastTick: 0, lastCheck: 0 })).toBe("resume");
  });
});

describe("useDirectoryUpdateCheck", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("checks at startup and reports the available release", async () => {
    const check = vi.fn().mockResolvedValue({ status: "available", release: "abc" });
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(check).toHaveBeenCalledTimes(1);
    expect(result.current).toBe("abc");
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

  it("clears the release once the source is up to date or unavailable", async () => {
    const check = vi.fn()
      .mockResolvedValueOnce({ status: "available", release: "abc" })
      .mockResolvedValueOnce({ status: "up-to-date", release: "abc" });
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(result.current).toBe("abc");
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current).toBeNull();
  });

  it("survives a failed check and retries at the next scheduled one", async () => {
    const check = vi.fn()
      .mockRejectedValueOnce(new Error("unreachable"))
      .mockResolvedValueOnce({ status: "available", release: "abc" });
    const { result } = renderHook(() => useDirectoryUpdateCheck(true, check));
    await act(async () => {});
    expect(result.current).toBeNull();
    await act(async () => { vi.advanceTimersByTime(CHECK_INTERVAL_MS); });
    expect(result.current).toBe("abc");
  });
});
