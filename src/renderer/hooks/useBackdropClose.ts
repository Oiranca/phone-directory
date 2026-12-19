import { useRef } from "react";
import type { MouseEvent } from "react";

const isOutsideDialogBox = (dialog: HTMLDialogElement, event: MouseEvent<HTMLDialogElement>) => {
  const box = dialog.getBoundingClientRect();
  return event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom;
};

/**
 * Handlers that close a modal `<dialog>` when the backdrop is clicked.
 *
 * A native dialog reports backdrop clicks with the dialog itself as the target,
 * and so does its own padding, so the pointer position is compared with the
 * dialog box. Both the press and the release must land on the backdrop: a
 * text selection that starts inside the dialog and ends outside it, or the
 * reverse, does not close it.
 */
export const useBackdropClose = (onClose: () => void) => {
  const pressedOnBackdrop = useRef(false);

  const isBackdropEvent = (event: MouseEvent<HTMLDialogElement>) =>
    event.target === event.currentTarget && isOutsideDialogBox(event.currentTarget, event);

  return {
    onMouseDown: (event: MouseEvent<HTMLDialogElement>) => {
      pressedOnBackdrop.current = isBackdropEvent(event);
    },
    onClick: (event: MouseEvent<HTMLDialogElement>) => {
      const startedOnBackdrop = pressedOnBackdrop.current;
      pressedOnBackdrop.current = false;
      if (startedOnBackdrop && isBackdropEvent(event)) onClose();
    }
  };
};
