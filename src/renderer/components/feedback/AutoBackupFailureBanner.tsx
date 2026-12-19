import { useEffect, useId, useState } from "react";
import { useAppStore } from "../../store/useAppStore";

/** How often a visible notice checks whether a later backup has resolved it. */
export const BACKUP_RECHECK_INTERVAL_MS = 30_000;
/** A backup must be this much newer than the failure to count, so clock skew cannot clear it by mistake. */
const NEWER_BACKUP_MARGIN_MS = 1_000;

/**
 * Fixed notice for an automatic backup that failed. The toast is gone in
 * seconds; this stays until the backup list holds a newer backup. "Success"
 * means exactly that: a contacts or automatic backup file created after the
 * failure, whether made from the backup card or by the next
 * automatic run, so the list is re-read every 30 s while the notice is shown.
 * It is a plain region, not an alert: the toast already announced the failure.
 */
export const AutoBackupFailureBanner = () => {
  const failure = useAppStore((state) => state.autoBackupFailure);
  const clearFailure = useAppStore((state) => state.clearAutoBackupFailure);
  const headingId = useId();
  // The failure this notice has already been checked against the backup list for,
  // so a failure a later backup already resolved is never shown, not even for a frame.
  const [checkedFailedAt, setCheckedFailedAt] = useState<string | null>(null);
  const failedAt = failure?.failedAt;

  useEffect(() => {
    if (!failedAt) return;
    let cancelled = false;
    const failedTime = new Date(failedAt).getTime();
    const check = () => {
      window.hospitalDirectory.listBackups().then((backups) => {
        if (cancelled) return;
        if (backups.some((backup) => new Date(backup.createdAt).getTime() > failedTime + NEWER_BACKUP_MARGIN_MS)) clearFailure();
        else setCheckedFailedAt(failedAt);
      }).catch(() => {
        if (!cancelled) setCheckedFailedAt(failedAt);
      });
    };
    check();
    const timer = setInterval(check, BACKUP_RECHECK_INTERVAL_MS);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [failedAt, clearFailure]);

  if (!failure || checkedFailedAt !== failure.failedAt) return null;

  return (
    <section aria-labelledby={headingId} className="rounded-3xl border border-red-300 bg-red-50 p-5 text-red-950">
      <h3 id={headingId} className="text-lg font-semibold">La copia de seguridad automática ha fallado</h3>
      {failure.message && <p className="mt-2 text-sm">{failure.message}</p>}
      <p className="mt-1 text-sm">Libera espacio o revisa los permisos de la carpeta de copias y crea una copia con «Crear copia de seguridad».</p>
    </section>
  );
};
