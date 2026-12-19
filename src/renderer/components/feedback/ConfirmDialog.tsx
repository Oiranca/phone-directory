import React, { useEffect, useId, useRef } from 'react';
import { useBackdropClose } from '../../hooks/useBackdropClose';

interface ConfirmDialogProps {
  isOpen: boolean;
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
  isDestructive?: boolean;
  confirmDisabled?: boolean;
  cancelDisabled?: boolean;
  busyMessage?: string;
  /**
   * Whether a click on the backdrop cancels the dialog. A dialog that would
   * discard unsaved or staged work passes false; Escape still cancels.
   */
  dismissOnBackdrop?: boolean;
  /**
   * Which button receives focus when the busy status unmounts while the dialog
   * stays open (the buttons became enabled again). Cancel by default, matching
   * the open-time choice; a dialog whose confirm is the retry passes "confirm".
   */
  focusOnRecover?: 'cancel' | 'confirm';
  /**
   * Optional extra content rendered between the message and the
   * action buttons (e.g. the merge-fields editor on the Deduplicate page).
   * Purely additive: omitting it preserves the exact prior dialog layout.
   */
  children?: React.ReactNode;
}

export function ConfirmDialog({
  isOpen,
  title,
  message,
  confirmLabel = 'Confirmar',
  cancelLabel = 'Cancelar',
  onConfirm,
  onCancel,
  isDestructive = false,
  confirmDisabled = false,
  cancelDisabled = false,
  busyMessage,
  dismissOnBackdrop = true,
  focusOnRecover = 'cancel',
  children
}: ConfirmDialogProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const cancelButtonRef = useRef<HTMLButtonElement>(null);
  const confirmButtonRef = useRef<HTMLButtonElement>(null);
  const busyStatusRef = useRef<HTMLParagraphElement>(null);
  const titleId = useId();
  const messageId = useId();
  // A busy dialog (cancel disabled) ignores the backdrop, like Escape.
  const backdropClose = useBackdropClose(() => {
    if (dismissOnBackdrop && !cancelDisabled) onCancel();
  });

  // Keeps a reference to the dialog node even after React removes it from the
  // tree (which happens the same render that `isOpen` flips to false), so the
  // close/focus-restore logic below can still act on it imperatively.
  const lastDialogNodeRef = useRef<HTMLDialogElement | null>(null);
  const setDialogRef = (node: HTMLDialogElement | null) => {
    dialogRef.current = node;
    if (node) lastDialogNodeRef.current = node;
  };

  // The element that had focus right before the dialog opened, so it can be
  // restored once the dialog closes (either normally or via parent unmount).
  const triggerRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (isOpen) {
      const dialog = dialogRef.current;
      if (dialog && !dialog.open) {
        triggerRef.current = (document.activeElement as HTMLElement | null) ?? null;
        dialog.showModal();
        // Move focus to a safe, enabled action right after opening. Prefer Cancel
        // (the non-destructive default); fall back to the first enabled action
        // (Confirm) if Cancel is disabled, so keyboard users never land on nothing.
        const focusTarget = !cancelDisabled
          ? cancelButtonRef.current
          : !confirmDisabled
            ? confirmButtonRef.current
            : busyStatusRef.current;
        focusTarget?.focus();
      } else if (
        cancelDisabled &&
        confirmDisabled &&
        (document.activeElement === cancelButtonRef.current || document.activeElement === confirmButtonRef.current)
      ) {
        busyStatusRef.current?.focus();
      } else if (
        (document.activeElement === document.body || document.activeElement === busyStatusRef.current) &&
        (!confirmDisabled || !cancelDisabled)
      ) {
        // The busy status unmounted as the buttons came back; do not leave focus on the body.
        const preferred = focusOnRecover === 'confirm' ? confirmButtonRef : cancelButtonRef;
        const fallback = focusOnRecover === 'confirm' ? cancelButtonRef : confirmButtonRef;
        const preferredDisabled = focusOnRecover === 'confirm' ? confirmDisabled : cancelDisabled;
        (preferredDisabled ? fallback : preferred).current?.focus();
      }
    } else {
      const dialog = lastDialogNodeRef.current;
      if (dialog?.open) {
        dialog.close();
      }
      triggerRef.current?.focus();
      triggerRef.current = null;
    }
  }, [isOpen, cancelDisabled, confirmDisabled, focusOnRecover]);

  // Safety net: if the parent unmounts this component entirely while the dialog
  // is still open (rather than flipping isOpen to false first), still close the
  // dialog and restore focus to the previously-focused trigger element. Uses
  // `lastDialogNodeRef`/`triggerRef` (not the possibly-nulled `dialogRef`)
  // because React detaches child refs before this cleanup runs.
  useEffect(() => {
    return () => {
      const dialog = lastDialogNodeRef.current;
      if (dialog?.open) {
        dialog.close();
      }
      triggerRef.current?.focus();
      triggerRef.current = null;
    };
  }, []);

  if (!isOpen) return null;

  return (
    <dialog
      ref={setDialogRef}
      {...backdropClose}
      onCancel={(event) => {
        event.preventDefault();
        if (!cancelDisabled) onCancel();
      }}
      className={`backdrop:bg-slate-900/50 p-6 rounded-3xl shadow-xl w-full border-0 focus:outline-hidden ${
        children ? 'max-w-lg' : 'max-w-md'
      }`}
      aria-labelledby={titleId}
      aria-describedby={messageId}
    >
      <h2 id={titleId} className="mb-4 break-words text-xl font-semibold text-scs-ink">{title}</h2>
      <p id={messageId} className={`break-words text-slate-600 leading-relaxed ${children ? 'mb-4' : 'mb-8'}`}>{message}</p>
      {busyMessage && (confirmDisabled || cancelDisabled) && (
        <p ref={busyStatusRef} role="status" aria-live="polite" tabIndex={-1} className="mb-4 break-words text-sm font-medium text-slate-700">
          {busyMessage}
        </p>
      )}
      {children && <div className="mb-6">{children}</div>}
      <div className="flex flex-wrap justify-end gap-3">
        <button
          ref={cancelButtonRef}
          type="button"
          onClick={() => { if (!cancelDisabled) onCancel(); }}
          disabled={cancelDisabled}
          className="px-4 py-2 text-sm font-medium text-slate-700 bg-white border border-slate-300 rounded-2xl hover:bg-slate-50 focus-ring touch-target disabled:opacity-60 disabled:cursor-not-allowed"
        >
          {cancelLabel}
        </button>
        <button
          ref={confirmButtonRef}
          type="button"
          onClick={() => { if (!confirmDisabled) onConfirm(); }}
          disabled={confirmDisabled}
          className={`px-4 py-2 text-sm font-medium text-white rounded-2xl focus-ring touch-target disabled:opacity-60 disabled:cursor-not-allowed ${
            isDestructive ? 'state-destructive' : 'bg-scs-blue hover:bg-scs-blueDark'
          }`}
        >
          {confirmLabel}
        </button>
      </div>
    </dialog>
  );
}
