import { useCallback, useEffect, useRef, useState } from "react";
import type { ContactRecord } from "../../shared/types/contact";
import type { DuplicatePair, DuplicateRecordSummary } from "../../shared/types/duplicate";
import { useToast } from "../components/feedback/ToastRegion";
import { toCompactToastMessage } from "../utils/toastMessage";
import { getVisiblePhoneLabel } from "../utils/phoneLabel";
import { ConfirmDialog } from "../components/feedback/ConfirmDialog";
import { MergeLossPreview } from "../components/deduplicate/MergeLossPreview";
import {
  buildInitialMergeDraft,
  diffMergeOverrides,
  MergeFieldsEditor,
  type MergeFieldsDraft
} from "../components/deduplicate/MergeFieldsEditor";
import { StatePanel } from "../components/feedback/StatePanel";
import { useAppStore } from "../store/useAppStore";
import { useRovingTabIndex } from "../hooks/useRovingTabIndex";
import { NameMergeSection } from "../components/deduplicate/NameMergeSection";

interface PairState {
  pair: DuplicatePair;
  keepId: string | null;
}

/** Spanish labels for duplicate-detection reason codes. */
const REASON_LABELS: Record<string, string> = {
  externalId: "ID externo idéntico",
  displayName: "Nombre idéntico",
  "displayName:fuzzy": "Nombre similar",
  "displayName:levenshtein": "Nombre similar (Levenshtein)",
  "dept+name": "Departamento y nombre coinciden",
};

function translateReason(reason: string): string {
  if (REASON_LABELS[reason]) return REASON_LABELS[reason]!;
  // phone reasons are "phone:<normalized-number>" — translate the prefix
  if (reason.startsWith("phone:")) return "Teléfono coincide";
  return reason;
}

/**
 * Finding C — the two records in a dedup pair frequently share the
 * same displayName (that's often why they were flagged as duplicates), which
 * previously produced two "Conservar" radios with IDENTICAL accessible names —
 * a screen reader user could not tell them apart.
 *
 * This builds a disambiguated accessible name for the "Conservar" radio:
 *  1. If department or the first phone number differ between the two records,
 *     append whichever distinguishing detail is available (most natural: the
 *     operator can already see these fields on the card).
 *  2. Otherwise (both records identical on every visible field) fall back to
 *     an explicit ordinal — "opción 1 de 2" / "opción 2 de 2" — which
 *     guarantees the two accessible names are always distinct.
 */
function buildKeepAriaLabel(
  record: DuplicateRecordSummary,
  otherRecord: DuplicateRecordSummary,
  position: number
): string {
  const distinguishing: string[] = [];

  if (record.department && record.department !== otherRecord.department) {
    distinguishing.push(record.department);
  }

  const firstPhone = record.phones[0]?.number;
  const otherFirstPhone = otherRecord.phones[0]?.number;
  if (firstPhone && firstPhone !== otherFirstPhone) {
    distinguishing.push(firstPhone);
  }

  if (distinguishing.length > 0) {
    return `Conservar ${record.displayName} (${distinguishing.join(", ")})`;
  }

  return `Conservar ${record.displayName}, opción ${position} de 2`;
}

const STORAGE_KEY_PREFIX = "dedup-dismissed-pairs";
const STORAGE_KEY_VERSION = "v1";

/**
 * djb2 hash — deterministic, synchronous, no external dependencies.
 * Used to derive a stable opaque identifier from the dataset file path so that
 * dismissed-pair lists stay isolated per dataset. Without this, switching
 * dataFilePath or opening a copied dataset that reuses contact IDs could silently
 * hide duplicate warnings for the wrong directory.
 */
function hashPath(path: string): string {
  let h = 5381;
  for (let i = 0; i < path.length; i++) {
    h = (((h << 5) + h) ^ path.charCodeAt(i)) >>> 0;
  }
  return h.toString(36);
}

/**
 * Build a dataset-scoped localStorage key.
 * Format: `dedup-dismissed-pairs:v1:<djb2(dataFilePath)>`
 *
 * Scope source: `settings.dataFilePath` from EditableAppSettings, which is
 * populated by the bootstrap IPC call before any page renders in normal
 * operation. Using the path (rather than a separate UUID) is intentional — it
 * is stable, derived from the real filesystem location, and does not require
 * persisting a separate dataset identifier.
 *
 * Falls back to the bare prefix (unscoped) when dataFilePath is absent. This
 * preserves backward compatibility with any dismissals written under the old
 * global key, and covers tests that do not seed settings or recovery-mode
 * renders where contacts.json is temporarily unavailable.
 */
export function buildStorageKey(dataFilePath: string | null | undefined): string {
  if (!dataFilePath) {
    return STORAGE_KEY_PREFIX;
  }
  return `${STORAGE_KEY_PREFIX}:${STORAGE_KEY_VERSION}:${hashPath(dataFilePath)}`;
}

export function readDismissedPairIds(storageKey: string): string[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(storageKey) ?? "[]");
    return Array.isArray(parsed) ? (parsed as string[]) : [];
  } catch {
    return [];
  }
}

export function writeDismissedPairId(storageKey: string, id: string): void {
  const existing = readDismissedPairIds(storageKey);
  if (!existing.includes(id)) {
    try {
      localStorage.setItem(storageKey, JSON.stringify([...existing, id]));
    } catch {
      // ignore write failures (quota exceeded, private browsing, etc.)
    }
  }
}

const DuplicatePairs = () => {
  const { pushToast } = useToast();
  const applyMergeResult = useAppStore((s) => s.applyMergeResult);
  // The full ContactRecord list is already loaded into the store at
  // bootstrap (needed for the merge-fields editor, which requires fields —
  // e.g. `type`, full phone metadata — that the lightweight
  // DuplicateRecordSummary payload deliberately omits for payload-size reasons).
  const contactRecords = useAppStore((s) => s.contacts?.records ?? []);
  const dataFilePath = useAppStore((s) => s.settings?.dataFilePath ?? null);
  const storageKey = buildStorageKey(dataFilePath);
  const [isLoading, setIsLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [pairStates, setPairStates] = useState<PairState[]>([]);
  const [mergingId, setMergingId] = useState<string | null>(null);
  // Total pairs found in this session, fixed at the first successful
  // load so the "X de Y revisados" counter tracks progress against a stable baseline
  // (subsequent refreshes after a merge intentionally shrink pairStates, not the total).
  // The baseline is tagged with the storageKey it was computed for, so switching the
  // active data file (which changes storageKey) invalidates the stale baseline instead
  // of leaving the previous dataset's total stuck as the denominator.
  const [pairTotalBaseline, setPairTotalBaseline] = useState<{
    key: string;
    total: number;
  } | null>(null);
  const initialPairTotal =
    pairTotalBaseline !== null && pairTotalBaseline.key === storageKey
      ? pairTotalBaseline.total
      : null;
  const [confirmState, setConfirmState] = useState<{
    pairId: string;
    keepRecord: { id: string; displayName: string };
    discardRecord: { id: string; displayName: string };
    // Full records (when available in the store) used to build the
    // optional merge-fields editor. Null when not found — the fast/default
    // keep-one-wholesale path always works regardless of these being present.
    keepFull: ContactRecord | null;
    discardFull: ContactRecord | null;
  } | null>(null);
  // Null until the user opts into editing surviving-record fields
  // before confirming ("Editar antes de fusionar"). Stays null on the default
  // fast path, so handleConfirmMerge sends no `overrides` — behaves exactly
  // like the pre-existing keep/discard-only merge.
  const [overridesDraft, setOverridesDraft] = useState<MergeFieldsDraft | null>(null);

  // Focus restoration refs
  // triggerRef — the "Fusionar" button that opened the confirm dialog
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  // headingRef — the duplicate-list page heading, focused when ≥1 pair remains after merge
  const headingRef = useRef<HTMLHeadingElement>(null);
  // emptyStateHeadingRef — the empty-state heading, focused when 0 pairs remain after merge
  const emptyStateHeadingRef = useRef<HTMLHeadingElement>(null);
  // pendingFocusRef — flag set before state updates to trigger focus restore in effect
  const pendingFocusRef = useRef<boolean>(false);
  // radioButtonRefs — tracks the "Conservar este" radio buttons by record id so
  // arrow-key navigation can move DOM focus to the newly-selected option
  // (roving tabindex pattern: only one radio per pair stays in the tab order).
  const radioButtonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());

  const handleRovingKeyDown = useRovingTabIndex({ previousKeys: ["ArrowUp", "ArrowLeft"], nextKeys: ["ArrowDown", "ArrowRight"] });

  // Restore focus after pairStates changes following a merge confirmation
  useEffect(() => {
    if (!pendingFocusRef.current) return;
    pendingFocusRef.current = false;
    // Try to focus the first "Conservar este" button in the updated list
    const firstKeepBtn = document.querySelector<HTMLButtonElement>("[data-keep-btn]");
    if (firstKeepBtn) {
      firstKeepBtn.focus();
    } else {
      // No more pairs: the duplicate-list heading (headingRef) has unmounted.
      // Focus the empty-state heading instead, which is now in the DOM.
      emptyStateHeadingRef.current?.focus();
    }
  }, [pairStates]);

  const handleDismissPair = (pairId: string) => {
    setPairStates((current) => current.filter((ps) => ps.pair.id !== pairId));
    writeDismissedPairId(storageKey, pairId);
  };

  // loadPairs is also called by the "Reintentar" error-state button for targeted retry
  const loadPairs = useCallback(async () => {
    try {
      setIsLoading(true);
      setLoadError(null);
      const result = await window.hospitalDirectory.detectDuplicates();
      const dismissed = readDismissedPairIds(storageKey);
      const filtered = result.pairs.filter((pair) => !dismissed.includes(pair.id));
      setPairStates(filtered.map((pair) => ({ pair, keepId: null })));
      // Capture the baseline only once per storageKey, on the first
      // successful load after that key is seen — later refreshes for the SAME dataset
      // (e.g. "Reintentar" or post-merge) must not reset the denominator, but switching
      // to a DIFFERENT dataset (storageKey changes) must recompute it.
      setPairTotalBaseline((current) =>
        current === null || current.key !== storageKey
          ? { key: storageKey, total: filtered.length }
          : current
      );
    } catch (error) {
      setLoadError(toCompactToastMessage(error, "No se pudieron cargar los duplicados."));
    } finally {
      setIsLoading(false);
    }
  // storageKey is stable in normal operation (set once at bootstrap); include it
  // so that if the operator changes dataFilePath the list reloads under the new scope.
  }, [storageKey]);

  useEffect(() => {
    void loadPairs();
  }, [loadPairs]);

  const handleKeepSelect = (pairId: string, keepId: string) => {
    setPairStates((current) =>
      current.map((ps) =>
        ps.pair.id === pairId ? { ...ps, keepId } : ps
      )
    );
  };

  // Roving-tabindex arrow key navigation for the "keep this / keep
  // both" radiogroup, built on the shared useRovingTabIndex hook.
  // ArrowUp/ArrowLeft moves to the previous option, ArrowDown/ArrowRight to the
  // next one, wrapping at both ends. Moves BOTH selection and DOM focus, per the
  // WAI-ARIA radiogroup keyboard contract.
  const handleRadioGroupKeyDown = (
    event: React.KeyboardEvent<HTMLDivElement>,
    pairId: string,
    optionIds: string[]
  ) => {
    handleRovingKeyDown(event, {
      itemIds: optionIds,
      // No fallback id: a radio can have DOM focus without being checked yet
      // (e.g. before any option has been picked), so — same as before this
      // extraction — the current position is derived only from the actually
      // focused radio (event.target), defaulting straight to index 0 when
      // that can't be resolved (not from `keepId`).
      onNavigate: (nextId) => {
        handleKeepSelect(pairId, nextId);
        radioButtonRefs.current.get(nextId)?.focus();
      }
    });
  };

  const handleMergeClick = (pairState: PairState, triggerEl: HTMLButtonElement) => {
    if (!pairState.keepId) {
      return;
    }

    // Store trigger so focus can be restored on cancel
    triggerRef.current = triggerEl;

    const keepRecord =
      pairState.pair.recordA.id === pairState.keepId
        ? pairState.pair.recordA
        : pairState.pair.recordB;
    const discardRecord =
      pairState.pair.recordA.id === pairState.keepId
        ? pairState.pair.recordB
        : pairState.pair.recordA;

    // Show confirmation dialog before merge
    setConfirmState({
      pairId: pairState.pair.id,
      keepRecord: { id: keepRecord.id, displayName: keepRecord.displayName },
      discardRecord: { id: discardRecord.id, displayName: discardRecord.displayName },
      keepFull: contactRecords.find((r) => r.id === keepRecord.id) ?? null,
      discardFull: contactRecords.find((r) => r.id === discardRecord.id) ?? null
    });
    // Fresh dialog: no field edits carried over from a previous pair
    setOverridesDraft(null);
  };

  const handleCancelDialog = () => {
    setConfirmState(null);
    setOverridesDraft(null);
    // Restore focus to the button that triggered the dialog
    requestAnimationFrame(() => {
      triggerRef.current?.focus();
    });
  };

  // Lazily opens the merge-fields editor, seeded from the keep
  // record + the same phone union the backend's automatic merge produces.
  const handleStartEditingFields = () => {
    if (!confirmState?.keepFull || !confirmState.discardFull) return;
    setOverridesDraft(buildInitialMergeDraft(confirmState.keepFull, confirmState.discardFull));
  };

  const handleConfirmMerge = async () => {
    if (!confirmState) return;

    // Prevent concurrent merges (disable all buttons during merge)
    if (mergingId) return;

    const mergedPairId = confirmState.pairId;
    const discardId = confirmState.discardRecord.id;

    // Only send `overrides` when the user actually opened the editor
    // AND changed something relative to the default merge result. Otherwise
    // this is `undefined` and the call below is byte-identical to the
    // pre-existing keep/discard-only request.
    const overrides =
      overridesDraft && confirmState.keepFull && confirmState.discardFull
        ? diffMergeOverrides(confirmState.keepFull, confirmState.discardFull, overridesDraft)
        : undefined;

    try {
      setMergingId(mergedPairId);

      // Stage A: IPC merge + store reconciliation — if this throws, merge genuinely failed
      const survivor = await window.hospitalDirectory.mergeContacts({
        keepId: confirmState.keepRecord.id,
        discardId,
        ...(overrides ? { overrides } : {})
      });

      // Reconcile the central store — remove discarded, upsert survivor
      applyMergeResult(survivor, discardId);
    } catch (error) {
      // Merge truly failed — report it and bail out without touching pair state
      const message = toCompactToastMessage(error, "No se pudo fusionar el duplicado. Inténtalo de nuevo.");
      pushToast({ type: "error", message });
      setMergingId(null);
      setConfirmState(null);
      setOverridesDraft(null);
      // Restore focus to the trigger button on failure too
      requestAnimationFrame(() => {
        triggerRef.current?.focus();
      });
      return;
    }

    // Stage B: merge committed — show success, then refresh the list
    pushToast({ type: "success", message: "Duplicado fusionado correctamente" });
    // Signal that the next pairStates update should restore focus
    pendingFocusRef.current = true;

    try {
      // Refresh all pairs to clear any pairs that referenced the discarded record
      const result = await window.hospitalDirectory.detectDuplicates();
      const dismissed = readDismissedPairIds(storageKey);
      setPairStates(
        result.pairs
          .filter((pair) => !dismissed.includes(pair.id))
          .map((pair) => ({ pair, keepId: null }))
      );
    } catch {
      // Refresh failed but the merge already committed — warn the operator to
      // reload rather than applying a partial local filter that could mask the
      // true list state.
      pendingFocusRef.current = false;
      pushToast({
        type: "warning",
        message: "La fusión se completó, pero la lista no pudo actualizarse. Recarga la página para ver los cambios."
      });
      // Focus was never restored by the pairStates effect (refresh didn't fire
      // setPairStates), so explicitly return focus to the trigger button now.
      requestAnimationFrame(() => {
        triggerRef.current?.focus();
      });
    } finally {
      setMergingId(null);
      setConfirmState(null);
      setOverridesDraft(null);
    }
  };

  if (isLoading) {
    return (
      <section role="status" aria-live="polite" aria-busy="true" className="rounded-3xl bg-white p-8 shadow-panel">
        <div className="flex items-center gap-3 text-slate-700">
          <svg
            className="h-5 w-5 animate-spin text-scs-blue"
            xmlns="http://www.w3.org/2000/svg"
            fill="none"
            viewBox="0 0 24 24"
            aria-hidden="true"
          >
            <circle className="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" strokeWidth="4" />
            <path className="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4z" />
          </svg>
          <span>Buscando duplicados…</span>
        </div>
      </section>
    );
  }

  // Error state: detection failure
  if (loadError) {
    return (
      <StatePanel
        role="alert"
        title="No se pudo cargar duplicados"
        message={loadError}
        action={
          <button
            type="button"
            onClick={() => void loadPairs()}
            aria-label="Reintentar detección de duplicados"
            className="focus-ring rounded-2xl bg-red-600 px-4 py-2 text-sm font-semibold text-white transition hover:bg-red-700"
          >
            Reintentar
          </button>
        }
      />
    );
  }

  // Empty state: no duplicates found (also rendered after the last pair is merged)
  if (pairStates.length === 0) {
    return (
      <StatePanel
        icon={
          <div className="rounded-full bg-emerald-50 p-4">
            <svg className="h-8 w-8 text-emerald-500" fill="none" viewBox="0 0 24 24" stroke="currentColor" aria-hidden="true">
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M5 13l4 4L19 7" />
            </svg>
          </div>
        }
        title="No se encontraron duplicados"
        // Stable focus target for post-merge keyboard flow when 0 pairs remain
        titleRef={emptyStateHeadingRef}
        message="El directorio no tiene registros con datos coincidentes."
      />
    );
  }

  return (
    <section aria-labelledby="deduplicate-page-title" className="flex flex-col gap-5">
      <div className="rounded-3xl bg-white p-5 shadow-panel">
        {/* tabIndex={-1} allows programmatic focus after all pairs are merged */}
        <h2
          id="deduplicate-page-title"
          ref={headingRef}
          tabIndex={-1}
          className="text-2xl font-semibold text-scs-blueDark focus:outline-hidden"
        >
          Duplicados detectados
        </h2>
        <p className="mt-1 text-sm text-slate-500">
          {pairStates.length} {pairStates.length === 1 ? "par encontrado" : "pares encontrados"}.
          Selecciona el registro a conservar y fusiona.
        </p>
        {/* Reviewed-pairs progress counter */}
        {initialPairTotal !== null && initialPairTotal > 0 && (
          <p aria-live="polite" aria-atomic="true" className="mt-1 text-xs text-slate-500">
            {Math.max(0, initialPairTotal - pairStates.length)} de {initialPairTotal} pares revisados
          </p>
        )}
      </div>

      <div className="flex flex-col gap-4">
        {pairStates.map((pairState) => {
          const { pair, keepId } = pairState;
          const isMerging = mergingId === pair.id;

          return (
            <article key={pair.id} className="rounded-3xl bg-white p-6 shadow-panel">
              <div className="mb-4 flex flex-wrap items-center gap-3">
                {/* Ids referenced by the radiogroup's aria-describedby below,
                    so screen readers announce similarity/reasons as context for this pair's choice. */}
                <span
                  id={`pair-score-${pair.id}`}
                  className="rounded-full bg-amber-100 px-3 py-1 text-xs font-semibold text-amber-900"
                >
                  Similitud {Math.round(pair.score * 100)}%
                </span>
                <div id={`pair-reasons-${pair.id}`} className="flex flex-wrap gap-2">
                  {pair.reasons.map((reason) => (
                    <span
                      key={reason}
                      className="rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-600"
                    >
                      {translateReason(reason)}
                    </span>
                  ))}
                </div>
              </div>

              {/* aria-live region: announces blocked/active status to screen readers */}
              <p aria-live="polite" className="sr-only">
                {isMerging
                  ? "Fusionando contactos…"
                  : (mergingId ? "Par en espera mientras se fusionan otros contactos." : "")}
              </p>

              <div
                role="radiogroup"
                aria-label="Elegir cuál conservar"
                aria-describedby={`pair-score-${pair.id} pair-reasons-${pair.id}`}
                className="grid gap-4 sm:grid-cols-2"
                onKeyDown={(event) =>
                  handleRadioGroupKeyDown(event, pair.id, [pair.recordA.id, pair.recordB.id])
                }
              >
                {[pair.recordA, pair.recordB].map((record, index) => {
                  const isSelected = keepId === record.id;
                  // Roving tabindex: only the selected option (or the first option
                  // when nothing is selected yet) stays in the tab order.
                  const isTabbable = (keepId ?? pair.recordA.id) === record.id;

                  return (
                    <div
                      key={record.id}
                      className={[
                        "rounded-2xl border p-4 transition",
                        isSelected
                          ? "border-scs-blue bg-scs-mist ring-1 ring-scs-blue"
                          : "border-slate-200 bg-slate-50"
                      ].join(" ")}
                    >
                      <h3 className="font-semibold text-scs-blueDark">{record.displayName}</h3>
                      {record.department && (
                        <p className="mt-1 text-xs text-slate-500">{record.department}</p>
                      )}
                      {record.phones.length > 0 && (
                        <ul className="mt-3 space-y-1">
                          {record.phones.map((phone) => (
                            <li key={phone.id} className="text-sm text-slate-700">
                              {getVisiblePhoneLabel(phone.label) ? <span className="font-medium">{getVisiblePhoneLabel(phone.label)}: </span> : null}
                              {phone.number}
                            </li>
                          ))}
                        </ul>
                      )}
                      {/* Fix 5: min-h-[44px] min-w-[44px] ensures WCAG 2.5.5 touch target ≥44×44px */}
                      <button
                        type="button"
                        role="radio"
                        aria-checked={isSelected}
                        aria-label={buildKeepAriaLabel(
                          record,
                          index === 0 ? pair.recordB : pair.recordA,
                          index + 1
                        )}
                        data-keep-btn
                        data-record-id={record.id}
                        ref={(el) => {
                          if (el) radioButtonRefs.current.set(record.id, el);
                          else radioButtonRefs.current.delete(record.id);
                        }}
                        tabIndex={isTabbable ? 0 : -1}
                        onClick={() => handleKeepSelect(pair.id, record.id)}
                        disabled={!!mergingId}
                        className={[
                          "focus-ring mt-4 min-h-[44px] min-w-[44px] w-full rounded-2xl px-4 py-2.5 text-sm font-semibold transition disabled:opacity-60",
                          isSelected
                            ? "bg-scs-blue text-white"
                            : "border border-slate-300 bg-white text-slate-700 hover:border-scs-blue hover:text-scs-blue"
                        ].join(" ")}
                      >
                        {isSelected ? "Seleccionado" : "Conservar este"}
                      </button>
                    </div>
                  );
                })}
              </div>

              {keepId && (
                <MergeLossPreview
                  keepRecord={pair.recordA.id === keepId ? pair.recordA : pair.recordB}
                  discardRecord={pair.recordA.id === keepId ? pair.recordB : pair.recordA}
                />
              )}

              <div className="mt-4 flex items-center justify-between gap-3">
                <button
                  type="button"
                  onClick={() => handleDismissPair(pair.id)}
                  disabled={!!mergingId}
                  title="Marcar como contactos distintos y no volver a sugerir"
                  aria-label={`No son el mismo contacto: ${pair.recordA.displayName} y ${pair.recordB.displayName}`}
                  className="focus-ring rounded-2xl border border-slate-300 bg-white px-4 py-2.5 text-sm font-semibold text-slate-700 transition hover:border-slate-400 hover:text-slate-900 disabled:opacity-60"
                >
                  No son el mismo contacto
                </button>
                {keepId && (
                  /* Fix 1: amber/warning styling + ⚠ icon to communicate destructive/irreversible action */
                  <button
                    type="button"
                    onClick={(e) => handleMergeClick(pairState, e.currentTarget)}
                    disabled={!!mergingId}
                    className="focus-ring inline-flex items-center gap-2 rounded-2xl bg-amber-500 px-6 py-3 text-sm font-semibold text-white transition hover:bg-amber-600 disabled:opacity-60"
                  >
                    {isMerging ? (
                      <>
                        <svg className="h-4 w-4 animate-spin" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" aria-hidden="true">
                          <circle className="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" strokeWidth="4" />
                          <path className="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4z" />
                        </svg>
                        Fusionando…
                      </>
                    ) : (
                      <>
                        <svg className="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" aria-hidden="true">
                          <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M12 9v2m0 4h.01M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z" />
                        </svg>
                        Fusionar
                      </>
                    )}
                  </button>
                )}
              </div>
            </article>
          );
        })}
      </div>

      {/* Fix 2: unambiguous copy — explicitly states which contact will be deleted */}
      <ConfirmDialog
        isOpen={!!confirmState}
        title="Confirmar fusión"
        message={
          confirmState
            ? `Se eliminará el contacto "${confirmState.discardRecord.displayName}" y sus datos únicos se añadirán a "${confirmState.keepRecord.displayName}". Esta acción no se puede deshacer.`
            : ""
        }
        confirmLabel="Fusionar"
        cancelLabel="Cancelar"
        onConfirm={() => void handleConfirmMerge()}
        onCancel={handleCancelDialog}
        isDestructive={true}
        dismissOnBackdrop={!overridesDraft}
      >
        {/* Additive: editing is opt-in, the default merge (no fields
            touched) behaves exactly as before. Only offered when the full
            records are available in the store (needed to prefill the editor). */}
        {confirmState?.keepFull && confirmState.discardFull && (
          overridesDraft ? (
            <MergeFieldsEditor
              keepRecord={confirmState.keepFull}
              discardRecord={confirmState.discardFull}
              draft={overridesDraft}
              onChange={setOverridesDraft}
            />
          ) : (
            <button
              type="button"
              onClick={handleStartEditingFields}
              className="focus-ring rounded-lg text-sm font-medium text-scs-blue hover:underline"
            >
              Editar campos antes de fusionar
            </button>
          )
        )}
      </ConfirmDialog>
    </section>
  );
};

export const DeduplicatePage = () => {
  // Merging by name changes the stored cards, so the pair list is rebuilt from scratch.
  const [pairsVersion, setPairsVersion] = useState(0);
  const dataFilePath = useAppStore((s) => s.settings?.dataFilePath ?? null);
  return (
    <div className="flex flex-col gap-5">
      <NameMergeSection
        onMerged={() => setPairsVersion((version) => version + 1)}
        hasDismissedPairs={() => readDismissedPairIds(buildStorageKey(dataFilePath)).length > 0}
      />
      <DuplicatePairs key={pairsVersion} />
    </div>
  );
};
