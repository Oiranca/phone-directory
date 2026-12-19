import { getPreferredResultPhone } from "../../services/search.service";
import type { ContactRecord } from "../../../shared/types/contact";
import {
  buildDisplayTitle,
  buildLocationTitleFallback,
  getPhoneInlinePrivacyFlags,
  isComposedHealthCenterName,
  isDuplicateOfDisplayName
} from "../../utils/directory-display";

interface DirectoryResultCardProps {
  record: ContactRecord;
  isSelected?: boolean;
  /** When omitted the card is a read-only summary (no button). */
  onSelect?: () => void;
}

export const DirectoryResultCard = ({ record, isSelected = false, onSelect }: DirectoryResultCardProps) => {
  const primaryPhone = getPreferredResultPhone(record);
  // The read-only variant always shows every phone number and no privacy marks.
  const readOnly = !onSelect;
  const privacyFlags = readOnly ? [] : getPhoneInlinePrivacyFlags(record.contactMethods.phones);
  const showPhoneOnCard = Boolean(primaryPhone && !primaryPhone.noPatientSharing);
  const listContext = [record.organization.department, buildLocationTitleFallback(record.location)]
    .filter((value, contextIndex, values) => Boolean(value?.trim()) && values.indexOf(value) === contextIndex)
    .join(" · ");
  // Subtitle combines the contact's name (unless it's just a
  // duplicate of organization.service, which happens for ODS-imported
  // records whose blank "Nombre" column fell back to the service
  // value) and their role/job title (ODS "Categoría"), joined with
  // " · " when both are present. Degrades gracefully to nothing when
  // neither is set.
  const nameLine = record.type === "department" ||
    isDuplicateOfDisplayName(record.organization.service, record.displayName) ||
    isComposedHealthCenterName(record)
    ? null
    : record.displayName;
  const categoryLine = record.organization.role || null;
  const subtitle = [nameLine, categoryLine].filter(Boolean).join(" · ");

  // The read-only variant wraps long text instead of truncating it.
  const textWrap = readOnly ? "break-words" : "truncate";

  const content = (
    <div className="min-w-0">
      {/* Prefix the title with the service when it adds context
          beyond displayName (see buildDisplayTitle). */}
      <h3 className={`${textWrap} font-semibold text-scs-blueDark`}>{buildDisplayTitle(record)}</h3>
      {listContext && <p className={`mt-1 ${textWrap} text-xs font-medium text-slate-500`}>{listContext}</p>}
      {/* Subtitle: name (unless duplicate of service) and role,
          joined with " · ". Omitted when empty — an empty <p>
          would still add its top margin as a blank gap. */}
      {subtitle && <p className={`mt-2 ${textWrap} text-sm text-slate-600`}>{subtitle}</p>}
      <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
        {readOnly ? (
          record.contactMethods.phones.length > 0 ? (
            record.contactMethods.phones.map((phone) => (
              <span key={phone.id} className="flex flex-wrap items-center gap-2">
                <span className="font-medium text-slate-700">{phone.number}</span>
                {phone.extension && <span className="font-medium text-slate-600">Corto: {phone.extension}</span>}
              </span>
            ))
          ) : (
            <span className="font-medium text-slate-700">Sin teléfono</span>
          )
        ) : (
          <>
            <span className="font-medium text-slate-700">{showPhoneOnCard ? primaryPhone?.number : primaryPhone ? "Ver teléfono en detalle" : "Sin teléfono"}</span>
            {showPhoneOnCard && primaryPhone?.extension && <span className="font-medium text-slate-600">Corto: {primaryPhone.extension}</span>}
          </>
        )}
        <span className="rounded-full bg-slate-100 px-2 py-1 text-xs font-semibold text-slate-600">{record.status === "active" ? "Activo" : "Inactivo"}</span>
        {privacyFlags.map((flag) => (
          <span
            key={flag}
            className={flag === "Confidencial"
              ? "rounded-full bg-red-100 px-2.5 py-1 text-xs font-semibold text-red-700"
              : "rounded-full bg-amber-100 px-2.5 py-1 text-xs font-semibold text-amber-900"}
          >
            {flag}
          </span>
        ))}
      </div>
    </div>
  );

  return (
    <li className="rounded-2xl border border-slate-200 bg-white shadow-panel">
      {onSelect ? (
        <button
          type="button"
          data-record-id={record.id}
          onClick={onSelect}
          aria-pressed={isSelected}
          className={[
            "w-full scroll-my-2 rounded-2xl p-4 text-left transition focus:outline-hidden focus-visible:ring-2 focus-visible:ring-scs-blue focus-visible:ring-offset-2",
            isSelected
              ? "bg-scs-mist shadow-xs ring-1 ring-scs-blue"
              : "hover:bg-slate-50"
          ].join(" ")}
        >
          {content}
        </button>
      ) : (
        <div className="w-full rounded-2xl p-4 text-left">{content}</div>
      )}
    </li>
  );
};
