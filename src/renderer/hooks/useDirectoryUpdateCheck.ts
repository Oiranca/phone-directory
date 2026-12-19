import { useEffect, useState } from "react";
import { checkDirectoryUpdate, type DirectoryUpdateCheck } from "../services/directory-update-api";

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

export const dueCheckReason = ({ now, lastTick, lastCheck }: Clock): CheckReason | null => {
  if (lastCheck === null) return "startup";
  if (now - lastTick > RESUME_GAP_MS) return "resume";
  if (now - lastCheck >= CHECK_INTERVAL_MS) return "interval";
  return null;
};

/**
 * Checks the configured update source at startup, every 12 hours and after the
 * machine resumes from sleep. Returns the release id when one is available.
 * Wall-clock ticks are used instead of one 12-hour timer because timers pause
 * while the machine sleeps on some platforms.
 */
export const useDirectoryUpdateCheck = (
  enabled: boolean,
  check: () => Promise<DirectoryUpdateCheck> = checkDirectoryUpdate
): string | null => {
  const [availableRelease, setAvailableRelease] = useState<string | null>(null);

  useEffect(() => {
    if (!enabled) return;

    let cancelled = false;
    let inFlight = false;
    let lastTick = Date.now();
    let lastCheck: number | null = null;

    const tick = () => {
      const now = Date.now();
      const reason = dueCheckReason({ now, lastTick, lastCheck });
      lastTick = now;
      if (!reason || inFlight) return;

      inFlight = true;
      lastCheck = now;
      check()
        .then((result) => {
          if (!cancelled) setAvailableRelease(result.status === "available" ? result.release : null);
        })
        .catch(() => {
          // An unreachable source is routine; the next scheduled check retries.
        })
        .finally(() => {
          inFlight = false;
        });
    };

    tick();
    const timer = setInterval(tick, TICK_MS);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [enabled, check]);

  return availableRelease;
};
