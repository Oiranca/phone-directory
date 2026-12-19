import { z } from "zod";
import { AREAS, RECORD_TYPES } from "../constants/catalogs.js";
import { normalizePhoneForStorage } from "../utils/matching.js";
import {
  MAX_DATASET_RECORDS,
  MAX_NESTED_COLLECTION_ITEMS
} from "../constants/json-limits.js";

const isoDateTimeString = z.string().datetime({ offset: true });
const autoBackupDefaults = {
  enabled: false,
  trigger: "launch" as const,
  intervalHours: 2,
  editCountThreshold: 10,
  retentionCount: 5
};

export const phoneContactSchema = z.object({
  id: z.string(),
  label: z.string().optional(),
  number: z.string()
    .transform(normalizePhoneForStorage)
    .pipe(z.string().min(1, "El teléfono es obligatorio.")),
  extension: z.string().optional(),
  // Full external numbers linked to this extension without creating duplicate UI entries.
  externalNumbers: z.array(z.object({
    number: z.string(),
    confidential: z.boolean(),
    noPatientSharing: z.boolean()
  })).max(MAX_NESTED_COLLECTION_ITEMS).optional(),
  kind: z.string(),
  isPrimary: z.boolean(),
  // Advisory presentation marker only — not an enforced access control; records and flagged values
  // remain fully searchable. See audit plan §4 P1-03 resolution.
  // NOTE: getPreferredResultPhone() in search.service.ts intentionally deprioritizes confidential
  // phones when selecting the default displayed number — this is UI convenience, not a security gate.
  confidential: z.boolean(),
  // Advisory presentation marker only — not an enforced access control; records and flagged values
  // remain fully searchable. See audit plan §4 P1-03 resolution.
  // NOTE: getPreferredResultPhone() in search.service.ts intentionally deprioritizes noPatientSharing
  // phones when selecting the default displayed number — this is UI convenience, not a security gate.
  noPatientSharing: z.boolean(),
  notes: z.string().optional()
});

export const emailContactSchema = z.object({
  id: z.string(),
  address: z.string(),
  label: z.string().optional(),
  isPrimary: z.boolean()
});

/**
 * Platform enum for social-media contacts.
 * Naming mirrors the existing kind/type enum convention: lowercase slug.
 */
export const socialPlatformSchema = z.enum([
  "instagram",
  "twitter",
  "facebook",
  "linkedin",
  "youtube",
  "tiktok",
  "web",
  "other"
]);

/**
 * Persisted social-media contact entry.
 * At least one of `handle` or `url` is required (enforced by .refine).
 * BACKWARD COMPAT: contactMethods.socials uses .default([]) so old records parse fine.
 */
/**
 * Validates that `url`, when present, uses only http: or https: scheme.
 * Rejects javascript:, data:, vbscript:, file:, and any other scheme.
 */
const isSafeHttpUrl = (url: string | undefined): boolean => {
  if (url === undefined || url.trim() === "") return true;
  try {
    const parsed = new URL(url);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
};

export const socialContactSchema = z.object({
  id: z.string(),
  platform: socialPlatformSchema,
  handle: z.string().optional(),
  url: z.string().optional(),
  label: z.string().optional(),
  isPrimary: z.boolean()
}).refine(
  (entry) => Boolean(entry.handle ?? entry.url),
  { message: "Cada entrada de red social necesita al menos un handle o una URL." }
).refine(
  (entry) => isSafeHttpUrl(entry.url),
  { message: "La URL de la red social debe usar http o https.", path: ["url"] }
);

/**
 * Persisted custom key-value field. Lets a user record ad-hoc
 * information the fixed form doesn't cover (e.g. "Número extranjero" for one
 * contact) without a schema change per new field. `id` is a stable entry
 * identifier only (mirrors the phones/emails/socials pattern for list
 * identity) — it is not shown to the user; `key`/`value` are the visible
 * label and content.
 */
export const customFieldSchema = z.object({
  id: z.string(),
  key: z.string(),
  value: z.string()
});

/**
 * Persisted "beeper" (pager) entry directly on a contact record.
 * Distinct from the manually-managed BeeperRecord / ImportedBeeperRecord
 * catalogs in schemas/beeper.schema.ts — this is a first-class field on the
 * contact itself (OIR-264). `number` is a plain free-form string, mirroring
 * phoneContactSchema.number — no digit-count/format validation.
 */
export const beeperEntrySchema = z.object({
  number: z.string(),
  label: z.string().optional()
});

const contactRecordSchemaBase = z.object({
  id: z.string(),
  externalId: z.string().optional(),
  // IDs of source records consolidated into this contact during master generation.
  mergedSourceIds: z.array(z.string()).max(MAX_NESTED_COLLECTION_ITEMS).optional(),
  type: z.enum(RECORD_TYPES),
  displayName: z.string().min(1),
  person: z.object({
    firstName: z.string().optional(),
    lastName: z.string().optional()
  }).optional(),
  organization: z.object({
    department: z.string().optional(),
    service: z.string().optional(),
    area: z.enum(AREAS).optional(),
    specialty: z.string().optional(),
    // Role/job title (ODS "Categoría" column, e.g. "Enfermero/a", "Jefe/a",
    // "Doctora/or"). No existing field represented this — added as a new optional
    // string field following the same pattern as the other organization fields.
    role: z.string().optional(),
    // Operating hours/schedule (ODS "Horario" column, e.g. "8:00-22:00").
    // No existing field represented this — added as a new optional string field.
    schedule: z.string().optional()
  }),
  location: z.object({
    center: z.string().optional(),
    building: z.string().optional(),
    floor: z.string().optional(),
    room: z.string().optional(),
    text: z.string().optional(),
    // ODS "Sector" column (e.g. "Enfermería", "Laboratorio"). Distinct
    // from department/service/area — added as a new optional string field
    // following the same pattern as building/floor/room.
    sector: z.string().optional(),
    // ODS "Sección" column (e.g. "Despacho", "Control", "Consulta",
    // "Citas", "Secretaría"). Added as a new optional string field.
    section: z.string().optional()
  }).optional(),
  contactMethods: z.object({
    phones: z.array(phoneContactSchema).max(MAX_NESTED_COLLECTION_ITEMS),
    emails: z.array(emailContactSchema).max(MAX_NESTED_COLLECTION_ITEMS),
    // BACKWARD COMPAT: existing persisted records have no `socials` field.
    // .default([]) ensures old datasets (contacts.json without this key) parse without errors.
    socials: z.array(socialContactSchema).max(MAX_NESTED_COLLECTION_ITEMS).default([])
  }),
  // BACKWARD COMPAT: existing persisted records have no `beepers` field.
  // .default([]) ensures old datasets (contacts.json without this key) parse without errors.
  // Top-level sibling of contactMethods (not nested inside it) — beepers are
  // conceptually distinct from phones/emails/socials. See OIR-264.
  beepers: z.array(beeperEntrySchema).max(MAX_NESTED_COLLECTION_ITEMS).default([]),
  aliases: z.array(z.string()).max(MAX_NESTED_COLLECTION_ITEMS),
  tags: z.array(z.string()).max(MAX_NESTED_COLLECTION_ITEMS),
  notes: z.string().optional(),
  // User-defined key/value pairs for information the fixed form
  // doesn't cover. Optional — absent on records that don't use it, including
  // all existing persisted records.
  customFields: z.array(customFieldSchema).max(MAX_NESTED_COLLECTION_ITEMS).optional(),
  status: z.enum(["active", "inactive"]),
  source: z.object({
    externalId: z.string().optional(),
    sheetSlug: z.string().optional(),
    sheetRow: z.string().optional()
  }).optional(),
  audit: z.object({
    createdAt: isoDateTimeString,
    updatedAt: isoDateTimeString,
    createdBy: z.string(),
    updatedBy: z.string()
  })
});

export const contactRecordSchema = z.preprocess((input) => {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return input;
  }

  const record = input as { beepers?: unknown; buscas?: unknown };

  if (record.beepers !== undefined || record.buscas === undefined) {
    return input;
  }

  return {
    ...record,
    beepers: record.buscas
  };
}, contactRecordSchemaBase);

export const directoryDatasetSchema = z.object({
  version: z.string(),
  exportedAt: isoDateTimeString,
  metadata: z.object({
    recordCount: z.number(),
    generatedFrom: z.string(),
    generatedBy: z.string(),
    editorName: z.string(),
    typeCounts: z.partialRecord(z.enum(RECORD_TYPES), z.number()),
    areaCounts: z.partialRecord(z.enum(AREAS), z.number())
  }),
  catalogs: z.object({
    recordTypes: z.array(z.enum(RECORD_TYPES)),
    areas: z.array(z.enum(AREAS))
  }),
  records: z.array(contactRecordSchema).max(MAX_DATASET_RECORDS)
});

export const appSettingsSchema = z.object({
  editorName: z.string(),
  dataFilePath: z.string().trim().min(1, "La ruta del archivo de datos es obligatoria."),
  backupDirectoryPath: z.string().trim().min(1, "La ruta de la carpeta de copias de seguridad es obligatoria."),
  managedPaths: z.object({
    dataFilePath: z.boolean(),
    backupDirectoryPath: z.boolean()
  }).optional(),
  ui: z.object({
    showInactiveByDefault: z.boolean(),
    autoBackup: z.object({
      enabled: z.boolean(),
      trigger: z.enum(["launch", "intervalHours", "editCount"]),
      intervalHours: z.number().int().min(1).max(168),
      editCountThreshold: z.number().int().min(1).max(1000),
      // Clamp historical user settings to the new five-copy limit instead of
      // rejecting an otherwise valid settings file during upgrade.
      retentionCount: z.number().int().min(1).max(100).transform((value) => Math.min(value, 5))
    }).default(autoBackupDefaults)
  }),
  // Timestamp of the last time the dataset was replaced/merged from an
  // external file import (JSON dataset-replace or CSV/spreadsheet bulk-import).
  // Not user-editable — written only by AppDataService.importDataset /
  // importCsvDataset. Absent until the first import ever happens.
  lastImportedAt: isoDateTimeString.optional(),
  // Absolute path to the single JSON file where directory releases are
  // published. Never a directory and never inside backupDirectoryPath.
  updateSourcePath: z.string().trim().min(1).optional()
});

export const editableAppSettingsSchema = appSettingsSchema.pick({
  editorName: true,
  dataFilePath: true,
  backupDirectoryPath: true,
  ui: true,
  lastImportedAt: true,
  updateSourcePath: true
}).extend({
  // "" is how a save clears the source; the backend never stores it.
  updateSourcePath: z.string().trim().optional()
});

const optionalTextField = () =>
  z.string().trim().optional().transform((value) => value || undefined);

export const editablePhoneContactSchema = z.object({
  id: z.string().min(1),
  label: optionalTextField(),
  number: z.string()
    .transform(normalizePhoneForStorage)
    .pipe(z.string().min(1, "El teléfono es obligatorio.")),
  extension: optionalTextField(),
  kind: z.string().trim().min(1, "El tipo de teléfono es obligatorio."),
  isPrimary: z.boolean(),
  // Advisory presentation marker only — not an enforced access control. See audit plan §4 P1-03 resolution.
  confidential: z.boolean(),
  // Advisory presentation marker only — not an enforced access control. See audit plan §4 P1-03 resolution.
  noPatientSharing: z.boolean(),
  notes: optionalTextField()
});

export const editableEmailContactSchema = z.object({
  id: z.string().min(1),
  address: z.string().trim().email("Introduce un correo electrónico válido."),
  label: optionalTextField(),
  isPrimary: z.boolean()
});

/**
 * Editable social-media contact entry.
 * Mirrors the EditablePhoneContact pattern: trim transforms applied,
 * at-least-one-of handle/url validated.
 */
export const editableSocialContactSchema = z.object({
  id: z.string().min(1),
  platform: socialPlatformSchema,
  handle: optionalTextField(),
  url: optionalTextField(),
  label: optionalTextField(),
  isPrimary: z.boolean()
}).refine(
  (entry) => Boolean(entry.handle ?? entry.url),
  { message: "Introduce un handle o una URL para la red social." }
).refine(
  (entry) => isSafeHttpUrl(entry.url),
  { message: "La URL de la red social debe usar http o https.", path: ["url"] }
);

/**
 * Editable custom key-value field entry. Mirrors the
 * EditablePhoneContact pattern: trim transforms applied, both key and value
 * required (an incomplete entry blocks save rather than being silently
 * dropped, same as a phone with no number).
 */
export const editableCustomFieldSchema = z.object({
  id: z.string().min(1),
  key: z.string().trim().min(1, "El nombre del campo es obligatorio."),
  value: z.string().trim().min(1, "El valor del campo es obligatorio.")
});

export const auditActionSchema = z.enum(["create", "update", "delete", "bulk-import", "dataset-replace", "restore-from-backup", "reset"]);

export const auditLogEntrySchema = z.object({
  timestamp: isoDateTimeString,
  editor: z.string(),
  action: auditActionSchema,
  recordId: z.string().optional(),
  recordName: z.string().optional(),
  changes: z.record(z.string(), z.object({ old: z.any().optional(), new: z.any() })).nullable().optional(),
  reason: z.string().nullable().optional(),
  recordsAffected: z.number().optional(),
  importSource: z.string().optional()
});

export const auditLogSchema = z.array(auditLogEntrySchema);

export const auditLogQueryParamsSchema = z.object({
  fromDate: z.string().optional(),
  toDate: z.string().optional(),
  editor: z.string().optional(),
  action: auditActionSchema.optional(),
  recordName: z.string().optional()
});

export const editableContactRecordSchema = z.object({
  id: z.string().optional(),
  externalId: optionalTextField(),
  type: z.enum(RECORD_TYPES, {
    error: "Selecciona un tipo de registro válido."
  }),
  displayName: z.string().trim().min(1, "Falta el nombre del contacto."),
  person: z.object({
    firstName: optionalTextField(),
    lastName: optionalTextField()
  }).optional(),
  organization: z.object({
    department: optionalTextField(),
    service: optionalTextField(),
    area: z.enum(AREAS).optional(),
    specialty: optionalTextField(),
    // See contactRecordSchema.organization.role for rationale.
    role: optionalTextField(),
    // See contactRecordSchema.organization.schedule for rationale.
    schedule: optionalTextField()
  }),
  location: z.object({
    center: optionalTextField(),
    building: optionalTextField(),
    floor: optionalTextField(),
    room: optionalTextField(),
    text: optionalTextField(),
    // See contactRecordSchema.location.sector for rationale.
    sector: optionalTextField(),
    // See contactRecordSchema.location.section for rationale.
    section: optionalTextField()
  }).optional(),
  contactMethods: z.object({
    phones: z.array(editablePhoneContactSchema),
    emails: z.array(editableEmailContactSchema),
    socials: z.array(editableSocialContactSchema).default([])
  }),
  // See contactRecordSchema.beepers for rationale (OIR-264).
  beepers: z.array(beeperEntrySchema).default([]),
  aliases: z.array(z.string().trim().min(1)).default([]),
  tags: z.array(z.string().trim().min(1)).default([]),
  notes: optionalTextField(),
  // See contactRecordSchema.customFields for rationale.
  customFields: z.array(editableCustomFieldSchema).optional(),
  status: z.enum(["active", "inactive"], {
    error: "Selecciona un estado válido."
  })
});

// ---------------------------------------------------------------------------
// Derived types — stable persisted/IPC domain types derived from Zod schemas.
// These are the single source of truth for serialization shape.
// UX-only types (form state, view models) remain in types/contact.ts.
// ---------------------------------------------------------------------------

/** Persisted phone entry — derived from the persistence schema. */
export type PhoneContact = z.infer<typeof phoneContactSchema>;

/** Persisted email entry — derived from the persistence schema. */
export type EmailContact = z.infer<typeof emailContactSchema>;

/** Persisted custom key-value field entry — derived from the persistence schema. */
export type CustomField = z.infer<typeof customFieldSchema>;

/** Social-media platform enum — derived from the persistence schema. */
export type SocialPlatform = z.infer<typeof socialPlatformSchema>;

/** Persisted social-media contact entry — derived from the persistence schema. */
export type SocialContact = z.infer<typeof socialContactSchema>;

/** Persisted beeper (pager) entry on a contact record — derived from the persistence schema. */
export type BeeperEntry = z.infer<typeof beeperEntrySchema>;

/** Persisted contact record — derived from the persistence schema. */
export type ContactRecord = z.infer<typeof contactRecordSchema>;

/** Persisted directory dataset — derived from the persistence schema. */
export type DirectoryDataset = z.infer<typeof directoryDatasetSchema>;

/**
 * Auto-backup trigger union — derived from the persistence schema.
 * Named alias for use in AppSettings sub-type exports.
 */
export type AutoBackupTrigger = z.infer<typeof appSettingsSchema>["ui"]["autoBackup"]["trigger"];

/**
 * Auto-backup settings block — derived from the persistence schema.
 * Named alias for use in AppSettings sub-type exports.
 */
export type AutoBackupSettings = z.infer<typeof appSettingsSchema>["ui"]["autoBackup"];

/** Full persisted application settings — derived from the persistence schema. */
export type AppSettings = z.infer<typeof appSettingsSchema>;

/** Editable slice of app settings sent over IPC — derived from the persistence schema. */
export type EditableAppSettings = z.infer<typeof editableAppSettingsSchema>;

/** Audit action union — derived from the audit schema. */
export type AuditAction = z.infer<typeof auditActionSchema>;

/** Persisted audit log entry — derived from the audit schema. */
export type AuditLogEntry = z.infer<typeof auditLogEntrySchema>;

/** Audit log query parameters — derived from the audit schema. */
export type AuditLogQueryParams = z.infer<typeof auditLogQueryParamsSchema>;
