import { z } from "zod";
import type { DirectoryDataset } from "./contact.js";

const countSchema = z.number().int().nonnegative();

/** One group of stored cards whose discarded values differ from the survivor's. */
export const nameMergeDifferingGroupSchema = z.object({
  displayName: z.string(),
  cardCount: countSchema,
  /** Field ids as `differingFields` names them in the import preview. */
  fields: z.array(z.string()).min(1)
});

export const nameMergeCountsSchema = z.object({
  groupCount: countSchema,
  removedCount: countSchema,
  addedPhoneCount: countSchema,
  differingGroupCount: countSchema
});

/** What merging the stored cards by name and service would do; nothing is written. */
export const nameMergePreviewSchema = nameMergeCountsSchema.extend({
  differingGroups: z.array(nameMergeDifferingGroupSchema),
  /** Identifies the contacts the preview was made from; the confirmation must send it back. */
  fingerprint: z.string().min(1)
});

export type NameMergePreview = z.infer<typeof nameMergePreviewSchema>;
export type NameMergeDifferingGroup = z.infer<typeof nameMergeDifferingGroupSchema>;
export type NameMergeCounts = z.infer<typeof nameMergeCountsSchema>;

/** The counts of a confirmed merge and the contacts as they are now stored. */
export type NameMergeResult = NameMergeCounts & { contacts: DirectoryDataset };
