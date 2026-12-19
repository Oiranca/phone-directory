import { useCallback, useEffect, useRef, useState } from "react";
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

interface PromptState {
  prompted: string | null;
  deferred: string | null;
}

/**
 * Decides whether a check result opens the update prompt. A prompt that is
 * already open is never repeated, and a deferred release comes back only on the
 * next 12-hour check, not on a resume or a restart-free recheck.
 */
export const nextPromptState = (
  state: PromptState,
  result: DirectoryUpdateCheck,
  reason: CheckReason
): PromptState => {
  if (result.status !== "available") {
    const settled = result.status === "up-to-date" || result.status === "not-configured";
    return { prompted: null, deferred: settled ? null : state.deferred };
  }
  if (state.prompted === result.release) return state;
  if (state.deferred === result.release && reason !== "interval") return state;
  return { prompted: result.release, deferred: null };
};

export interface DirectoryUpdateCheckState {
  release: string | null;
  defer: () => void;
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
  const promptState = useRef<PromptState>({ prompted: null, deferred: null });

  const commit = useCallback((next: PromptState) => {
    promptState.current = next;
    setRelease(next.prompted);
  }, []);

  const defer = useCallback(() => {
    commit({ prompted: null, deferred: promptState.current.prompted });
  }, [commit]);

  const markApplied = useCallback(() => {
    commit({ prompted: null, deferred: null });
  }, [commit]);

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
          if (!cancelled) commit(nextPromptState(promptState.current, result, reason));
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
  }, [enabled, check, commit]);

  return { release, defer, markApplied };
};
