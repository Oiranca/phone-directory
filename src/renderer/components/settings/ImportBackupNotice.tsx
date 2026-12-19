import { useEffect, useRef, useState } from "react";
import type { RefObject } from "react";
import { PathDisplay } from "../feedback/PathDisplay";

/** How long the notice stays once nobody is reading or using it. */
export const IMPORT_BACKUP_NOTICE_TIMEOUT_MS = 15_000;

interface ImportBackupNoticeProps {
  backupDirectoryPath: string;
  onDismiss: () => void;
  onShowRecovery: () => void;
  /** Where focus goes if it was inside the notice when it closes. */
  returnFocusRef: RefObject<HTMLElement | null>;
}

/**
 * Says where the backup taken before an import is. Closes itself after 15 s,
 * but the countdown is held while the pointer is over it or focus is inside,
 * and starts again from zero once both have left. It is a plain region, not a
 * live region: the success toast already announced the import.
 */
export const ImportBackupNotice = ({ backupDirectoryPath, onDismiss, onShowRecovery, returnFocusRef }: ImportBackupNoticeProps) => {
  const sectionRef = useRef<HTMLElement>(null);
  const [isHovered, setIsHovered] = useState(false);
  const [hasFocus, setHasFocus] = useState(false);
  const dismissRef = useRef<() => void>(() => undefined);
  const isPaused = isHovered || hasFocus;

  dismissRef.current = () => {
    if (sectionRef.current?.contains(document.activeElement)) returnFocusRef.current?.focus();
    onDismiss();
  };

  useEffect(() => {
    if (isPaused) return;
    const timer = setTimeout(() => dismissRef.current(), IMPORT_BACKUP_NOTICE_TIMEOUT_MS);
    return () => clearTimeout(timer);
  }, [isPaused]);

  return (
    <section
      ref={sectionRef}
      aria-label="Copia de seguridad de la importación"
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      onFocus={() => setHasFocus(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) setHasFocus(false);
      }}
      className="mt-6 rounded-2xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-950"
    >
      <div className="flex items-start justify-between gap-3">
        <p className="font-semibold">Importación aplicada.</p>
        <button
          type="button"
          onClick={() => dismissRef.current()}
          className="focus-ring shrink-0 rounded-full border border-emerald-300 bg-white px-3 py-1 text-sm font-semibold text-emerald-900"
        >
          Cerrar
        </button>
      </div>
      <p className="mt-1">
        Antes de importar se guardó una copia de seguridad en la carpeta de copias. Si necesitas deshacer
        la importación, importa esa copia desde «Importar».
      </p>
      <PathDisplay path={backupDirectoryPath} className="mt-2" />
      <div className="mt-3">
        <button
          type="button"
          onClick={onShowRecovery}
          className="focus-ring rounded-full border border-emerald-300 bg-white px-3 py-1 text-sm font-semibold text-emerald-900"
        >
          Ver cómo recuperar la copia
        </button>
      </div>
    </section>
  );
};
