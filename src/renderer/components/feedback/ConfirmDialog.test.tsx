import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ConfirmDialog } from './ConfirmDialog';

describe('ConfirmDialog', () => {
  afterEach(() => {
    cleanup();
  });

  const defaultProps = {
    isOpen: true,
    title: 'Confirm Delete',
    message: 'Are you sure you want to delete this?',
    onConfirm: vi.fn(),
    onCancel: vi.fn(),
  };

  it('renders correctly when open', () => {
    render(<ConfirmDialog {...defaultProps} />);
    expect(screen.getByText('Confirm Delete')).toBeInTheDocument();
    expect(screen.getByText('Are you sure you want to delete this?')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Confirmar' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Cancelar' })).toBeInTheDocument();
  });

  it('renders nothing when closed', () => {
    const { container } = render(<ConfirmDialog {...defaultProps} isOpen={false} />);
    expect(container.firstChild).toBeNull();
  });

  it('calls onConfirm when confirm button is clicked', () => {
    render(<ConfirmDialog {...defaultProps} />);
    fireEvent.click(screen.getByRole('button', { name: 'Confirmar' }));
    expect(defaultProps.onConfirm).toHaveBeenCalled();
  });

  it('calls onCancel when cancel button is clicked', () => {
    render(<ConfirmDialog {...defaultProps} />);
    fireEvent.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(defaultProps.onCancel).toHaveBeenCalled();
  });

  it('prevents native cancel desync and delegates closing through onCancel', () => {
    render(<ConfirmDialog {...defaultProps} />);
    const dialog = screen.getByRole('dialog');
    const cancelEvent = new Event('cancel', { cancelable: true });

    fireEvent(dialog, cancelEvent);

    expect(cancelEvent.defaultPrevented).toBe(true);
    expect(defaultProps.onCancel).toHaveBeenCalled();
  });

  describe('backdrop click', () => {
    const BOX = { left: 100, right: 500, top: 100, bottom: 400 };
    const OUTSIDE = { clientX: 10, clientY: 10 };
    const INSIDE_PADDING = { clientX: 110, clientY: 110 };

    const renderWithBox = (props: Partial<typeof defaultProps> & Record<string, unknown> = {}) => {
      const onCancel = vi.fn();
      render(<ConfirmDialog {...defaultProps} onCancel={onCancel} {...props} />);
      const dialog = screen.getByRole('dialog');
      dialog.getBoundingClientRect = () => ({ ...BOX, width: 400, height: 300, x: 100, y: 100, toJSON: () => ({}) });
      return { dialog, onCancel };
    };

    const press = (target: Element, point: { clientX: number; clientY: number }) => {
      fireEvent.mouseDown(target, point);
      fireEvent.click(target, point);
    };

    it('cancels when the backdrop is pressed and released', () => {
      const { dialog, onCancel } = renderWithBox();

      press(dialog, OUTSIDE);

      expect(onCancel).toHaveBeenCalledOnce();
    });

    it('does not cancel when the dialog padding is clicked', () => {
      const { dialog, onCancel } = renderWithBox();

      press(dialog, INSIDE_PADDING);

      expect(onCancel).not.toHaveBeenCalled();
    });

    it('does not cancel when content inside the dialog is clicked', () => {
      const { onCancel } = renderWithBox();

      press(screen.getByText('Confirm Delete'), OUTSIDE);

      expect(onCancel).not.toHaveBeenCalled();
    });

    it('does not cancel when a selection starts inside and is released on the backdrop', () => {
      const { dialog, onCancel } = renderWithBox();

      fireEvent.mouseDown(screen.getByText('Confirm Delete'), INSIDE_PADDING);
      fireEvent.click(dialog, OUTSIDE);

      expect(onCancel).not.toHaveBeenCalled();
    });

    it('does not cancel when the press starts on the backdrop and is released inside', () => {
      const { dialog, onCancel } = renderWithBox();

      fireEvent.mouseDown(dialog, OUTSIDE);
      fireEvent.click(dialog, INSIDE_PADDING);

      expect(onCancel).not.toHaveBeenCalled();
    });

    it('stays open on backdrop click when dismissOnBackdrop is false, yet still cancels on Escape', () => {
      const { dialog, onCancel } = renderWithBox({ dismissOnBackdrop: false });

      press(dialog, OUTSIDE);
      expect(onCancel).not.toHaveBeenCalled();

      fireEvent(dialog, new Event('cancel', { cancelable: true }));
      expect(onCancel).toHaveBeenCalledOnce();
    });

    it('stays open on backdrop click while cancel is disabled', () => {
      const { dialog, onCancel } = renderWithBox({ cancelDisabled: true, confirmDisabled: true });

      press(dialog, OUTSIDE);

      expect(onCancel).not.toHaveBeenCalled();
    });
  });

  it('wires unique accessible ids for title and message', () => {
    const { rerender } = render(<ConfirmDialog {...defaultProps} />);
    const firstDialog = screen.getByRole('dialog');
    const firstTitleId = firstDialog.getAttribute('aria-labelledby');
    const firstMessageId = firstDialog.getAttribute('aria-describedby');

    rerender(
      <div>
        <ConfirmDialog {...defaultProps} />
        <ConfirmDialog {...defaultProps} title="Otro diálogo" />
      </div>
    );

    const dialogs = screen.getAllByRole('dialog');
    expect(dialogs[0]?.getAttribute('aria-labelledby')).not.toBe(dialogs[1]?.getAttribute('aria-labelledby'));
    expect(dialogs[0]?.getAttribute('aria-describedby')).not.toBe(dialogs[1]?.getAttribute('aria-describedby'));
    expect(firstTitleId).toBeTruthy();
    expect(firstMessageId).toBeTruthy();
  });

  it('uses custom labels', () => {
    render(
      <ConfirmDialog 
        {...defaultProps} 
        confirmLabel="Eliminar" 
        cancelLabel="Volver" 
      />
    );
    expect(screen.getByRole('button', { name: 'Eliminar' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Volver' })).toBeInTheDocument();
  });

  it('wraps action buttons when narrow viewports cannot fit both labels', () => {
    render(<ConfirmDialog {...defaultProps} confirmLabel="Importar archivo con nombre largo" />);
    expect(screen.getByRole('button', { name: 'Cancelar' }).parentElement).toHaveClass('flex-wrap');
  });

  it('applies destructive styling when isDestructive is true', () => {
    render(<ConfirmDialog {...defaultProps} isDestructive={true} />);
    const confirmButton = screen.getByRole('button', { name: 'Confirmar' });
    expect(confirmButton).toHaveClass('state-destructive');
  });

  it('puts Cancel before the primary action and aligns the pair to the right', () => {
    render(<ConfirmDialog {...defaultProps} />);
    const cancel = screen.getByRole('button', { name: 'Cancelar' });
    const confirm = screen.getByRole('button', { name: 'Confirmar' });

    expect(cancel.parentElement).toBe(confirm.parentElement);
    expect(cancel.parentElement).toHaveClass('justify-end');
    expect(cancel.compareDocumentPosition(confirm) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('never focuses a destructive primary action when it opens', () => {
    render(<ConfirmDialog {...defaultProps} isDestructive={true} />);

    expect(screen.getByRole('button', { name: 'Confirmar' })).toHaveClass('state-destructive');
    expect(screen.getByRole('button', { name: 'Confirmar' })).not.toHaveFocus();
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();
  });

  it('does not style a non-destructive primary action as destructive', () => {
    render(<ConfirmDialog {...defaultProps} />);

    expect(screen.getByRole('button', { name: 'Confirmar' })).not.toHaveClass('state-destructive');
  });

  // ── Acceptance criterion 1: disabled-confirm state ──────────────────────────

  it('marks confirm button as disabled when confirmDisabled is true', () => {
    render(<ConfirmDialog {...defaultProps} confirmDisabled={true} />);
    const confirmButton = screen.getByRole('button', { name: 'Confirmar' });
    expect(confirmButton).toBeDisabled();
  });

  it('confirm button is not disabled by default', () => {
    render(<ConfirmDialog {...defaultProps} />);
    const confirmButton = screen.getByRole('button', { name: 'Confirmar' });
    expect(confirmButton).not.toBeDisabled();
  });

  it('does not mark confirm button as disabled when confirmDisabled is false', () => {
    render(<ConfirmDialog {...defaultProps} confirmDisabled={false} />);
    const confirmButton = screen.getByRole('button', { name: 'Confirmar' });
    expect(confirmButton).not.toBeDisabled();
  });

  it('does not fire onConfirm when confirm button is clicked while confirmDisabled is true', () => {
    const onConfirm = vi.fn();
    render(<ConfirmDialog {...defaultProps} onConfirm={onConfirm} confirmDisabled={true} />);
    // The onClick guard (`if (confirmDisabled) return;`) prevents the call
    // even when fireEvent.click bypasses the disabled attribute (e.g. a
    // programmatic/synthetic click), keeping it defensively symmetric with
    // the cancel button's existing guard.
    fireEvent.click(screen.getByRole('button', { name: 'Confirmar' }));
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it('marks cancel button as disabled when cancelDisabled is true', () => {
    render(<ConfirmDialog {...defaultProps} cancelDisabled={true} />);
    const cancelButton = screen.getByRole('button', { name: 'Cancelar' });
    expect(cancelButton).toBeDisabled();
  });

  it('does not fire onCancel when cancel button is clicked while cancelDisabled is true', () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog {...defaultProps} onCancel={onCancel} cancelDisabled={true} />);
    // The onClick guard (`if (!cancelDisabled) onCancel()`) prevents the call
    // even when fireEvent.click bypasses the disabled attribute.
    fireEvent.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(onCancel).not.toHaveBeenCalled();
  });

  // ── Acceptance criterion 2: Escape-to-dismiss ────────────────────────────────

  it('fires onCancel when the native cancel event (Escape) is dispatched on the dialog', () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog {...defaultProps} onCancel={onCancel} />);
    const dialog = screen.getByRole('dialog');
    fireEvent(dialog, new Event('cancel', { cancelable: true }));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('prevents the native cancel event default to keep dialog state under React control', () => {
    render(<ConfirmDialog {...defaultProps} />);
    const dialog = screen.getByRole('dialog');
    const cancelEvent = new Event('cancel', { cancelable: true });
    fireEvent(dialog, cancelEvent);
    expect(cancelEvent.defaultPrevented).toBe(true);
  });

  it('does not fire onCancel on Escape when cancelDisabled is true', () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog {...defaultProps} onCancel={onCancel} cancelDisabled={true} />);
    const dialog = screen.getByRole('dialog');
    fireEvent(dialog, new Event('cancel', { cancelable: true }));
    expect(onCancel).not.toHaveBeenCalled();
  });

  // ── Focus management contract ────────────────────────────────────────────────

  it('moves focus to the Cancel button right after the dialog opens', () => {
    render(<ConfirmDialog {...defaultProps} />);
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();
  });

  it('falls back to focusing the first enabled action (Confirm) when Cancel is disabled', () => {
    render(<ConfirmDialog {...defaultProps} cancelDisabled={true} />);
    expect(screen.getByRole('button', { name: 'Confirmar' })).toHaveFocus();
  });

  it('keeps focus inside the dialog on the busy status when both actions are disabled', () => {
    render(
      <ConfirmDialog
        {...defaultProps}
        confirmDisabled={true}
        cancelDisabled={true}
        busyMessage="Importando el archivo JSON…"
      />
    );

    expect(screen.getByRole('status')).toHaveFocus();
  });

  it('moves focus from the disabled confirm action to the busy status', () => {
    const { rerender } = render(<ConfirmDialog {...defaultProps} busyMessage="Importando el archivo JSON…" />);
    screen.getByRole('button', { name: 'Confirmar' }).focus();

    rerender(
      <ConfirmDialog
        {...defaultProps}
        confirmDisabled={true}
        cancelDisabled={true}
        busyMessage="Importando el archivo JSON…"
      />
    );

    expect(screen.getByRole('status')).toHaveFocus();
  });

  const busyThenIdle = (extra: Record<string, unknown> = {}) => {
    const busy = (
      <ConfirmDialog
        {...defaultProps}
        confirmDisabled={true}
        cancelDisabled={true}
        busyMessage="Importando el archivo JSON…"
        {...extra}
      />
    );
    const { rerender } = render(busy);
    expect(screen.getByRole('status')).toHaveFocus();
    rerender(<ConfirmDialog {...defaultProps} {...extra} />);
  };

  it('moves focus to Cancel when the busy status unmounts and the dialog stays open', () => {
    busyThenIdle();
    expect(document.body).not.toHaveFocus();
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();
  });

  it('moves focus to Confirm on recovery when the dialog asks for it', () => {
    busyThenIdle({ focusOnRecover: 'confirm' });
    expect(screen.getByRole('button', { name: 'Confirmar' })).toHaveFocus();
  });

  it('falls back to the enabled button when the preferred one is still disabled', () => {
    busyThenIdle({ focusOnRecover: 'confirm', confirmDisabled: true });
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();
  });

  it('restores focus to the trigger element when the dialog is closed via Cancel', () => {
    function Wrapper() {
      const [isOpen, setIsOpen] = useState(false);
      return (
        <div>
          <button type="button" onClick={() => setIsOpen(true)}>Abrir</button>
          <ConfirmDialog
            {...defaultProps}
            isOpen={isOpen}
            onCancel={() => setIsOpen(false)}
          />
        </div>
      );
    }

    render(<Wrapper />);
    const trigger = screen.getByRole('button', { name: 'Abrir' });
    trigger.focus();
    expect(trigger).toHaveFocus();

    fireEvent.click(trigger);
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();

    fireEvent.click(screen.getByRole('button', { name: 'Cancelar' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it('restores focus to the trigger element when the dialog is closed via Confirm', () => {
    function Wrapper() {
      const [isOpen, setIsOpen] = useState(false);
      return (
        <div>
          <button type="button" onClick={() => setIsOpen(true)}>Abrir</button>
          <ConfirmDialog
            {...defaultProps}
            isOpen={isOpen}
            onConfirm={() => setIsOpen(false)}
          />
        </div>
      );
    }

    render(<Wrapper />);
    const trigger = screen.getByRole('button', { name: 'Abrir' });
    trigger.focus();

    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole('button', { name: 'Confirmar' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it('restores focus to the trigger element when the parent unmounts the dialog while open', () => {
    function Wrapper({ mounted }: { mounted: boolean }) {
      return (
        <div>
          <button type="button">Abrir</button>
          {mounted && <ConfirmDialog {...defaultProps} />}
        </div>
      );
    }

    const { rerender } = render(<Wrapper mounted={false} />);
    const trigger = screen.getByRole('button', { name: 'Abrir' });
    trigger.focus();
    expect(trigger).toHaveFocus();

    rerender(<Wrapper mounted={true} />);
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();

    rerender(<Wrapper mounted={false} />);

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it('restores focus to the trigger element when the isOpen prop flips to false directly (not via Cancel/Confirm)', () => {
    function Harness({ open }: { open: boolean }) {
      return (
        <div>
          <button type="button">Abrir</button>
          <ConfirmDialog {...defaultProps} isOpen={open} />
        </div>
      );
    }

    const { rerender } = render(<Harness open={false} />);
    const trigger = screen.getByRole('button', { name: 'Abrir' });
    trigger.focus();
    expect(trigger).toHaveFocus();

    rerender(<Harness open={true} />);
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();

    // The parent flips `isOpen` to false directly (e.g. an external state
    // controller), never going through this component's Cancel/Confirm
    // handlers. The effect keyed on `isOpen` must still close the dialog
    // and restore focus to the trigger.
    rerender(<Harness open={false} />);

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it('keeps the dialog open and focus inside it when onConfirm does not synchronously close (isOpen stays true)', () => {
    let confirmCount = 0;

    function Harness({ isOpen }: { isOpen: boolean }) {
      return (
        <div>
          <button type="button">Abrir</button>
          <ConfirmDialog
            {...defaultProps}
            isOpen={isOpen}
            onConfirm={() => {
              // Simulates deferred work (e.g. an async IPC call) that only
              // flips `isOpen` to false later, once it resolves — not
              // synchronously from within the click handler.
              confirmCount += 1;
            }}
          />
        </div>
      );
    }

    const { rerender } = render(<Harness isOpen={false} />);
    const trigger = screen.getByRole('button', { name: 'Abrir' });
    trigger.focus();
    expect(trigger).toHaveFocus();

    rerender(<Harness isOpen={true} />);
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();

    fireEvent.click(screen.getByRole('button', { name: 'Confirmar' }));
    expect(confirmCount).toBe(1);

    // `isOpen` never flipped to false, so the dialog must remain open and
    // focus must stay inside it — not jump back to the trigger — until the
    // parent actually closes it.
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Cancelar' })).toHaveFocus();
    expect(trigger).not.toHaveFocus();

    rerender(<Harness isOpen={false} />);
    expect(trigger).toHaveFocus();
  });
});
