import { useCallback, useEffect, useRef, useState } from "react";
import {
  checkDirectoryUpdate,
  deferDirectoryUpdate,
  skipDirectoryUpdate,
  type DirectoryUpdateCheck
} from "../services/directory-update-api";
import { useDirectoryUpdateStatus } from "../store/useDirectoryUpdateStatus";

export const CHECK_INTERVAL_MS = 12 * 60 * 60 * 1000;
export const TICK_MS = 60 * 1000;
// A tick that arrives much later than scheduled means the machine was asleep.
export const RESUME_GAP_MS = 5 * TICK_MS;

interface Clock {
  now: number;
  lastTick: number;
  lastCheck: number | null;
}

/** Due at startup, every twelve hours, and after a gap only a sleeping machine produces. */
export const isCheckDue = ({ now, lastTick, lastCheck }: Clock): boolean =>
  lastCheck === null || now - lastCheck >= CHECK_INTERVAL_MS || now - lastTick > RESUME_GAP_MS;

/**
 * The release to prompt for after a check. A prompt that is already open is
 * never repeated, an unreachable source keeps it open, and any other answer
 * (applied, deferred, skipped, nothing configured) closes it. Deferral itself
 * is persisted by the backend, so a restart does not bring a release back early.
 */
export const nextPrompted = (prompted: string | null, result: DirectoryUpdateCheck): string | null => {
  if (result.status === "available") return result.release;
  if (result.status === "unavailable") return prompted;
  return null;
};

// Keeps the Settings status line in step with what the user just decided.
const record = (result: DirectoryUpdateCheck) =>
  useDirectoryUpdateStatus.setState({ lastCheck: { at: Date.now(), result } });

export interface DirectoryUpdateCheckState {
  release: string | null;
  defer: () => void;
  skip: () => void;
  /** `recorded` is false when the import succeeded but the backend could not record the release. */
  markApplied: (recorded?: boolean) => void;
}

/**
 * Checks the configured update source at startup, every 12 hours and after the
 * machine resumes from sleep. `release` is the id to prompt for, or null.
 * Wall-clock ticks are used instead of one 12-hour timer because timers pause
 * while the machine sleeps on some platforms.
 */
export const useDirectoryUpdateCheck = (
  enabled: boolean,
  check: () => Promise<DirectoryUpdateCheck> = checkDirectoryUpdate
): DirectoryUpdateCheckState => {
  const [release, setRelease] = useState<string | null>(null);
  const prompted = useRef<string | null>(null);
  const lastCheck = useRef<number | null>(null);

  const show = useCallback((next: string | null) => {
    prompted.current = next;
    setRelease(next);
  }, []);

  const defer = useCallback(() => {
    const current = prompted.current;
    show(null);
    if (current === null) return;
    // Hide it until the next scheduled check, which is twelve hours after the last one.
    const until = (lastCheck.current ?? Date.now()) + CHECK_INTERVAL_MS;
    record({ status: "deferred", release: current });
    void deferDirectoryUpdate(current, until).catch(() => {
      // Not persisted: the release may be offered again on the next check.
    });
  }, [show]);

  const skip = useCallback(() => {
    const current = prompted.current;
    show(null);
    if (current === null) return;
    record({ status: "skipped", release: current });
    void skipDirectoryUpdate(current).catch(() => {
      // Not persisted: the release may be offered again on the next check.
    });
  }, [show]);

  const markApplied = useCallback((recorded = true) => {
    const current = prompted.current;
    show(null);
    // An unrecorded release is offered again by the next check, so do not say it is up to date.
    if (current !== null) record({ status: recorded ? "up-to-date" : "available", release: current });
  }, [show]);

  useEffect(() => {
    if (!enabled) return;

    let cancelled = false;
    let inFlight = false;
    let rerunQueued = false;
    let lastTick = Date.now();

    const run = () => {
      inFlight = true;
      lastCheck.current = Date.now();
      check()
        .then((result) => {
          if (cancelled) return;
          show(nextPrompted(prompted.current, result));
          record(result);
        })
        .catch(() => {
          // An unreachable source is routine; the next scheduled check retries.
          if (!cancelled) {
            record({ status: "unavailable" });
          }
        })
        .finally(() => {
          inFlight = false;
          if (rerunQueued && !cancelled) {
            rerunQueued = false;
            run();
          }
        });
    };

    const tick = () => {
      // Leave lastTick alone while a check runs so a resume gap is not lost.
      if (inFlight) return;
      const now = Date.now();
      const due = isCheckDue({ now, lastTick, lastCheck: lastCheck.current });
      lastTick = now;
      if (due) run();
    };

    useDirectoryUpdateStatus.setState({ checkNow: () => { if (inFlight) rerunQueued = true; else run(); } });
    tick();
    const timer = setInterval(tick, TICK_MS);
    return () => {
      cancelled = true;
      clearInterval(timer);
      // A remount (React.StrictMode) must run its own startup check, because
      // this effect's in-flight result is dropped by `cancelled`.
      lastCheck.current = null;
      useDirectoryUpdateStatus.setState({ checkNow: () => {} });
    };
  }, [enabled, check, show]);

  return { release, defer, skip, markApplied };
};
