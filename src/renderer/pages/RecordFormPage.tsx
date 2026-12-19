import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useBlocker } from "react-router";
import { ConfirmDialog } from "../components/feedback/ConfirmDialog";
import { LoadingStatus } from "../components/feedback/LoadingStatus";
import { StatePanel } from "../components/feedback/StatePanel";
import { CustomFieldsSection } from "../components/contact-form/CustomFieldsSection";
import { EmailsSection } from "../components/contact-form/EmailsSection";
import { IdentitySection } from "../components/contact-form/IdentitySection";
import { OrganizationLocationSection } from "../components/contact-form/OrganizationLocationSection";
import { PhonesSection } from "../components/contact-form/PhonesSection";
import { SocialsSection } from "../components/contact-form/SocialsSection";
import { useContactForm } from "../hooks/useContactForm";

export const RecordFormPage = () => {
  const {
    isEditing,
    isLoading,
    hasContacts,
    hasSettings,
    existingRecordMissing,
    formState,
    setFormState,
    isDirtyRef,
    fieldErrors,
    isSubmitting,
    liveMessage,
    setLiveMessage,
    availableAreas,
    existingCustomFieldKeys,
    displayNameInputRef,
    addPhoneButtonRef,
    addEmailButtonRef,
    addCustomFieldButtonRef,
    phoneNumberInputRefs,
    emailAddressInputRefs,
    customFieldKeyInputRefs,
    clearFieldError,
    updatePhone,
    removePhone,
    updateEmail,
    removeEmail,
    updateSocial,
    removeSocial,
    updateCustomField,
    removeCustomField,
    setPendingFocusTarget,
    handleSubmit,
    handleDelete
  } = useContactForm();

  /**
   * Block navigation (including the Cancelar links below) when the form has
   * unsaved changes. isDirtyRef is a stable MutableRefObject — the callback
   * reads the current value at navigation time, avoiding stale-closure
   * issues. A clean form navigates away immediately with no extra friction.
   */
  const shouldBlock = useCallback(() => isDirtyRef.current, [isDirtyRef]);
  const blocker = useBlocker(shouldBlock);
  const notFoundTitleRef = useRef<HTMLHeadingElement>(null);
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false);
  const [extraDataOpen, setExtraDataOpen] = useState<boolean | null>(null);

  /**
   * Guard window close / reload / browser unload when the form is dirty.
   * useBlocker only intercepts React Router navigation — it does not cover
   * Electron window close, page reload, or unload triggered outside the
   * router. The native beforeunload prompt covers those remaining paths.
   */
  useEffect(() => {
    const handleBeforeUnload = (event: BeforeUnloadEvent) => {
      if (!isDirtyRef.current) {
        return;
      }
      event.preventDefault();
      event.returnValue = "";
    };

    window.addEventListener("beforeunload", handleBeforeUnload);
    return () => window.removeEventListener("beforeunload", handleBeforeUnload);
  }, [isDirtyRef]);

  // Moves focus to the "record not found" heading as soon as it mounts, since
  // this can be reached via direct navigation (e.g. a stale link) with no
  // prior focus context to fall back on.
  useEffect(() => {
    if (existingRecordMissing) {
      notFoundTitleRef.current?.focus();
    }
  }, [existingRecordMissing]);

  if (isLoading || !hasContacts || !hasSettings) {
    return <LoadingStatus message="Cargando formulario…" className="rounded-3xl bg-white p-6 shadow-panel" />;
  }

  if (existingRecordMissing) {
    return (
      <StatePanel
        title="Registro no encontrado"
        titleRef={notFoundTitleRef}
        message="El registro solicitado ya no está disponible o fue eliminado."
        action={
          <Link
            to="/"
            className="inline-flex rounded-full bg-scs-blue px-5 py-3 text-sm font-semibold text-white"
          >
            Volver a la agenda
          </Link>
        }
      />
    );
  }

  const hasExtraData = Boolean(
    formState.organization.department ||
    formState.organization.service ||
    formState.organization.area ||
    formState.organization.specialty ||
    formState.location.center ||
    formState.location.building ||
    formState.location.floor ||
    formState.location.room ||
    formState.location.text ||
    formState.contactMethods.emails.length ||
    formState.contactMethods.socials.length ||
    formState.customFields.length ||
    formState.notes
  );
  const hasExtraErrors = Object.keys(fieldErrors).some((path) =>
    path.startsWith("contactMethods.emails") || path.startsWith("customFields")
  );

  return (
    <section aria-labelledby="record-form-page-title" className="rounded-3xl bg-white p-4 shadow-panel sm:p-6">
      <div className="border-b border-slate-200 pb-3 sm:pb-5">
        <div>
          <h2 id="record-form-page-title" className="text-2xl font-semibold text-scs-blueDark">
            {isEditing ? formState.displayName || "Actualizar contacto" : "Alta de contacto"}
          </h2>
        </div>
      </div>

      <p role="status" aria-live="polite" aria-atomic="true" className="sr-only">
        {liveMessage}
      </p>

      <form className="mt-4 space-y-4 sm:mt-6 sm:space-y-6" data-keyboard-submit noValidate onSubmit={handleSubmit}>
        <IdentitySection
          formState={formState}
          fieldErrors={fieldErrors}
          setFormState={setFormState}
          displayNameInputRef={displayNameInputRef}
          clearFieldError={clearFieldError}
        />

        <PhonesSection
          phones={formState.contactMethods.phones}
          fieldErrors={fieldErrors}
          addPhoneButtonRef={addPhoneButtonRef}
          phoneNumberInputRefs={phoneNumberInputRefs}
          setFormState={setFormState}
          setLiveMessage={setLiveMessage}
          setPendingFocusTarget={setPendingFocusTarget}
          updatePhone={updatePhone}
          removePhone={removePhone}
          clearFieldError={clearFieldError}
        />

        <details
          className="rounded-3xl border border-slate-200 bg-slate-50/60"
          open={hasExtraErrors || (extraDataOpen ?? hasExtraData)}
          onToggle={(event) => setExtraDataOpen(event.currentTarget.open)}
        >
          <summary className="focus-ring cursor-pointer rounded-3xl p-5 text-lg font-semibold text-scs-blueDark">
            Más datos del contacto
          </summary>
          <div className="space-y-6 border-t border-slate-200 p-4">
            <OrganizationLocationSection
              formState={formState}
              setFormState={setFormState}
              availableAreas={availableAreas}
            />
            <EmailsSection
              emails={formState.contactMethods.emails}
              fieldErrors={fieldErrors}
              addEmailButtonRef={addEmailButtonRef}
              emailAddressInputRefs={emailAddressInputRefs}
              setFormState={setFormState}
              setLiveMessage={setLiveMessage}
              setPendingFocusTarget={setPendingFocusTarget}
              updateEmail={updateEmail}
              removeEmail={removeEmail}
              clearFieldError={clearFieldError}
            />

            <SocialsSection
              socials={formState.contactMethods.socials}
              setFormState={setFormState}
              setLiveMessage={setLiveMessage}
              updateSocial={updateSocial}
              removeSocial={removeSocial}
            />

            <CustomFieldsSection
              customFields={formState.customFields}
              existingCustomFieldKeys={existingCustomFieldKeys}
              fieldErrors={fieldErrors}
              addCustomFieldButtonRef={addCustomFieldButtonRef}
              customFieldKeyInputRefs={customFieldKeyInputRefs}
              setFormState={setFormState}
              setLiveMessage={setLiveMessage}
              setPendingFocusTarget={setPendingFocusTarget}
              updateCustomField={updateCustomField}
              removeCustomField={removeCustomField}
              clearFieldError={clearFieldError}
            />

            <section className="rounded-3xl border border-slate-200 bg-slate-50/60 p-5">
              <label htmlFor="notes" className="text-sm font-medium text-slate-700">Notas</label>
              <textarea
                id="notes"
                value={formState.notes ?? ""}
                onChange={(event) => setFormState((current) => ({ ...current, notes: event.target.value }))}
                rows={6}
                className="mt-2 w-full rounded-2xl border border-slate-200 bg-slate-50 px-4 py-3 text-sm outline-hidden ring-scs-blue transition focus-visible:border-scs-blue focus-visible:ring-2"
              />
            </section>
          </div>
        </details>

        <div className="sticky bottom-[72px] z-20 -mx-4 flex flex-wrap gap-2 border-t border-slate-200 bg-white/95 p-3 shadow-panel sm:static sm:mx-0 sm:justify-end sm:border-0 sm:bg-transparent sm:p-0 sm:pt-8 sm:shadow-none">
          {isEditing ? (
            <button
              type="button"
              onClick={() => setDeleteConfirmOpen(true)}
              disabled={isSubmitting}
              className="w-full rounded-2xl border border-red-300 bg-white px-5 py-3 text-sm font-semibold text-red-700 sm:mr-auto sm:w-auto"
            >
              Eliminar contacto
            </button>
          ) : null}
          <Link
            to="/"
            data-keyboard-cancel
            aria-label="Cancelar sin guardar los cambios"
            className="min-h-11 flex-1 whitespace-nowrap rounded-2xl border border-slate-300 bg-white px-2 py-3 text-center text-sm font-semibold text-slate-700 sm:flex-none sm:px-5"
          >
            Cancelar
          </Link>
          <button
            type="submit"
            disabled={isSubmitting}
            className="min-h-11 flex-1 whitespace-nowrap rounded-2xl bg-scs-blue px-2 py-3 text-sm font-semibold text-white shadow-xs disabled:opacity-60 sm:flex-none sm:px-5"
          >
            {isSubmitting ? "Guardando…" : isEditing ? "Guardar cambios" : "Crear registro"}
          </button>
        </div>
      </form>

      {/* Unsaved-changes guard: shown when a Cancelar link (or any other router
          navigation) is attempted while the form is dirty. */}
      <ConfirmDialog
        isOpen={blocker.state === "blocked"}
        title="Cambios sin guardar"
        message="¿Seguro que quieres salir? Los cambios no guardados se perderán."
        confirmLabel="Salir sin guardar"
        cancelLabel="Seguir editando"
        onConfirm={() => blocker.proceed?.()}
        onCancel={() => blocker.reset?.()}
        isDestructive
      />
      <ConfirmDialog
        isOpen={deleteConfirmOpen}
        title="Confirmar eliminación"
        message="Se creará una copia de seguridad antes de eliminar este contacto. Esta acción no se puede deshacer."
        confirmLabel={isSubmitting ? "Eliminando…" : "Eliminar contacto"}
        cancelLabel="Cancelar"
        onConfirm={() => void handleDelete()}
        onCancel={() => setDeleteConfirmOpen(false)}
        isDestructive
        confirmDisabled={isSubmitting}
        cancelDisabled={isSubmitting}
      />
    </section>
  );
};
