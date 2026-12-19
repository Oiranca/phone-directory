export type ImportStep = 1 | 2 | 3;

const STEPS = ["Elegir archivo", "Revisar", "Confirmar"] as const;

/**
 * The import path as three numbered steps. State is carried by text
 * ("completado", "paso actual") and `aria-current`, never by colour alone.
 */
export const ImportSteps = ({ current }: { current: ImportStep }) => (
  <ol aria-label="Pasos de la importación" className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
    {STEPS.map((label, index) => {
      const step = index + 1;
      const isCurrent = step === current;
      const isDone = step < current;
      return (
        <li key={label} aria-current={isCurrent ? "step" : undefined} className="flex items-center gap-2">
          <span
            aria-hidden="true"
            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-full border text-xs font-semibold ${
              isCurrent
                ? "border-amber-900 bg-amber-900 text-white"
                : isDone
                  ? "border-amber-900 bg-white text-amber-900"
                  : "border-slate-500 bg-white text-slate-600"
            }`}
          >
            {isDone ? "✓" : step}
          </span>
          <span className={isCurrent ? "font-semibold text-amber-950" : "font-medium text-slate-700"}>
            {label}
            {isDone && <span className="sr-only"> (completado)</span>}
            {isCurrent && <span className="sr-only"> (paso actual)</span>}
          </span>
        </li>
      );
    })}
  </ol>
);
