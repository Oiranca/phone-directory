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

export type CheckReason = "startup" | "resume" | "interval";

interface Clock {
  now: number;
  lastTick: number;
  lastCheck: number | null;
}

// "interval" wins over "resume": a machine that slept past twelve hours is due
// for the scheduled check, and the reason says why.
export const dueCheckReason = ({ now, lastTick, lastCheck }: Clock): CheckReason | null => {
  if (lastCheck === null) return "startup";
  if (now - lastCheck >= CHECK_INTERVAL_MS) return "interval";
  if (now - lastTick > RESUME_GAP_MS) return "resume";
  return null;
};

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

export interface DirectoryUpdateCheckState {
  release: string | null;
  defer: () => void;
  skip: () => void;
  markApplied: () => void;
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
    void deferDirectoryUpdate(current, until).catch(() => {
      // Not persisted: the release may be offered again on the next check.
    });
  }, [show]);

  const skip = useCallback(() => {
    const current = prompted.current;
    show(null);
    if (current === null) return;
    void skipDirectoryUpdate(current).catch(() => {
      // Not persisted: the release may be offered again on the next check.
    });
  }, [show]);

  const markApplied = useCallback(() => show(null), [show]);

  useEffect(() => {
    if (!enabled) return;

    let cancelled = false;
    let inFlight = false;
    let lastTick = Date.now();

    const run = () => {
      inFlight = true;
      lastCheck.current = Date.now();
      check()
        .then((result) => {
          if (cancelled) return;
          show(nextPrompted(prompted.current, result));
          useDirectoryUpdateStatus.setState({ lastCheck: { at: Date.now(), result } });
        })
        .catch(() => {
          // An unreachable source is routine; the next scheduled check retries.
          if (!cancelled) {
            useDirectoryUpdateStatus.setState({
              lastCheck: { at: Date.now(), result: { status: "unavailable", message: "" } }
            });
          }
        })
        .finally(() => {
          inFlight = false;
        });
    };

    const tick = () => {
      // Leave lastTick alone while a check runs so a resume gap is not lost.
      if (inFlight) return;
      const now = Date.now();
      const reason = dueCheckReason({ now, lastTick, lastCheck: lastCheck.current });
      lastTick = now;
      if (reason) run();
    };

    useDirectoryUpdateStatus.setState({ checkNow: () => { if (!inFlight) run(); } });
    tick();
    const timer = setInterval(tick, TICK_MS);
    return () => {
      cancelled = true;
      clearInterval(timer);
      useDirectoryUpdateStatus.setState({ checkNow: () => {} });
    };
  }, [enabled, check, show]);

  return { release, defer, skip, markApplied };
};
