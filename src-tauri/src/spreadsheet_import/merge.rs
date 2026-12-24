//! Merges the rows that different sheets hold for the same contact.

use std::collections::{HashMap, HashSet};

use super::{
    deadline::Deadline,
    row::{flag, ImportRow, PhoneEntry},
    text::{ascii_digits, normalize_display_name},
};

/// A placeholder name shared by unrelated Agenda rows; never an identity.
pub(crate) const GENERIC_AGENDA_DISPLAY_NAME: &str = "facultativo/a";
const NO_VALID_PHONES_WARNING: &str = "[AVISO: registro combinado sin teléfonos válidos]";

/// Identity of a row for merging, or `None` for a row without a name.
///
/// Two rows are one contact only when name, service and location all match. An
/// Agenda row (the only kind with a blank area) must also match on department,
/// so the same role listed in two department books stays two contacts.
///
/// This is the rule inside one import. Against the stored contacts the rule is
/// `crate::import_merge::stable_merge_keys`: it joins on name, service and
/// department alone, so a file without a building or a floor still reaches the
/// stored card, but it also needs a phone and a name other than the generic
/// one, and it compares the department for every row, not only Agenda rows.
/// A change here needs the same change there.
fn merge_identity_key(record: &ImportRow) -> Option<String> {
    let display_name = normalize_display_name(&record.display_name);

    if display_name.is_empty() {
        return None;
    }

    let is_agenda_row = record.area.is_empty();
    let department = if is_agenda_row { normalize_display_name(&record.department) } else { String::new() };
    let source_row = if is_agenda_row && display_name == GENERIC_AGENDA_DISPLAY_NAME { record.external_id.as_str() } else { "" };

    Some(
        [
            display_name.as_str(),
            department.as_str(),
            &normalize_display_name(&record.service),
            &normalize_display_name(&record.building),
            &normalize_display_name(&record.floor),
            &normalize_display_name(&record.sector),
            &normalize_display_name(&record.section),
            source_row,
        ]
        .join("::"),
    )
}

/// All phones of the group, each number once. A number listed twice keeps its
/// first position and the strictest privacy flags of its occurrences.
fn combine_phones(group: &[&ImportRow]) -> Vec<PhoneEntry> {
    let mut combined: Vec<PhoneEntry> = Vec::new();
    let mut index_by_digits: HashMap<String, usize> = HashMap::new();

    for entry in group.iter().filter_map(|record| record.phones.as_ref()).flatten() {
        let digits = ascii_digits(&entry.number);

        if digits.is_empty() {
            continue;
        }

        match index_by_digits.get(&digits) {
            Some(index) => {
                let kept = &mut combined[*index];
                kept.confidential |= entry.confidential;
                kept.no_patient_sharing |= entry.no_patient_sharing;
                kept.is_primary |= entry.is_primary;
                kept.is_merged_duplicate = true;
            }
            None => {
                index_by_digits.insert(digits, combined.len());
                combined.push(entry.clone());
            }
        }
    }

    combined
}

fn merged_source_ids(group: &[&ImportRow]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();

    for id in group.iter().map(|record| &record.external_id).filter(|id| !id.is_empty()) {
        if seen.insert(id) {
            ids.push(id.clone());
        }
    }

    ids
}

fn clear_phone_slots(record: &mut ImportRow) {
    for slot in [&mut record.phone1_label, &mut record.phone1_number, &mut record.phone1_kind, &mut record.phone1_notes] {
        slot.clear();
    }
    for slot in [&mut record.phone2_label, &mut record.phone2_number, &mut record.phone2_kind, &mut record.phone2_notes] {
        slot.clear();
    }
    for slot in [&mut record.phone1_is_primary, &mut record.phone1_confidential, &mut record.phone1_no_patient_sharing] {
        *slot = flag(false);
    }
    for slot in [&mut record.phone2_is_primary, &mut record.phone2_confidential, &mut record.phone2_no_patient_sharing] {
        *slot = flag(false);
    }
}

/// Rewrites the two template phone slots from the merged phone list.
fn fill_phone_slots(record: &mut ImportRow, phones: &[PhoneEntry]) {
    clear_phone_slots(record);
    record.phone1_extension.clear();
    record.phone2_extension.clear();

    if let Some(first) = phones.first() {
        record.phone1_label = "Principal".to_owned();
        record.phone1_number = first.number.clone();
        record.phone1_kind = first.kind.to_owned();
        record.phone1_is_primary = flag(first.is_primary);
        record.phone1_confidential = flag(first.confidential);
        record.phone1_no_patient_sharing = flag(first.no_patient_sharing);
    }

    if let Some(second) = phones.get(1) {
        record.phone2_label = "Secundario".to_owned();
        record.phone2_number = second.number.clone();
        record.phone2_kind = second.kind.to_owned();
        record.phone2_confidential = flag(second.confidential);
        record.phone2_no_patient_sharing = flag(second.no_patient_sharing);
    }
}

/// The group as one row: the first row's fields with every row's phones.
fn merge_group(group: &[&ImportRow]) -> ImportRow {
    let mut merged = group[0].clone();
    let phones = combine_phones(group);
    let source_ids = merged_source_ids(group);

    if source_ids.len() > 1 {
        merged.merged_source_ids = Some(source_ids);
    }

    if phones.is_empty() {
        merged.notes = if merged.notes.is_empty() { NO_VALID_PHONES_WARNING.to_owned() } else { format!("{} | {NO_VALID_PHONES_WARNING}", merged.notes) };
        clear_phone_slots(&mut merged);
    } else {
        fill_phone_slots(&mut merged, &phones);
    }

    merged.phones = Some(phones);
    merged
}

/// Merges rows with the same identity into the position of the first one.
/// Rows without a phone list or without a name pass through untouched.
pub fn merge_records_by_display_name(records: Vec<ImportRow>, deadline: Deadline) -> Result<Vec<ImportRow>, String> {
    let keys: Vec<Option<String>> = records.iter().map(|record| record.phones.as_ref().and_then(|_| merge_identity_key(record))).collect();
    let mut groups: HashMap<&str, Vec<&ImportRow>> = HashMap::new();

    for (record, key) in records.iter().zip(&keys) {
        deadline.check()?;
        if let Some(key) = key {
            groups.entry(key).or_default().push(record);
        }
    }

    let mut merged = Vec::with_capacity(records.len());

    for (record, key) in records.iter().zip(&keys) {
        deadline.check()?;
        match key.as_deref().map(|key| groups.remove(key)) {
            None => merged.push(record.clone()),
            Some(Some(group)) if group.len() == 1 => merged.push(record.clone()),
            Some(Some(group)) => merged.push(merge_group(&group)),
            // A later row of a group already merged at its first row.
            Some(None) => {}
        }
    }

    Ok(merged)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{super::deadline::timed_out, *};

    fn same_service_row(index: usize) -> ImportRow {
        ImportRow { display_name: "Servicio igual".to_owned(), external_id: format!("fila-{index}"), phones: Some(Vec::new()), ..ImportRow::default() }
    }

    #[test]
    fn merges_rows_of_one_contact_keeping_each_source_id_once_in_order() {
        let rows = vec![same_service_row(0), same_service_row(1), same_service_row(0), same_service_row(2)];

        let merged = merge_records_by_display_name(rows, Deadline::for_import()).expect("merge is within its time");

        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].merged_source_ids, Some(vec!["fila-0".to_owned(), "fila-1".to_owned(), "fila-2".to_owned()]));
    }

    #[test]
    fn merging_past_the_deadline_is_stopped() {
        let rows = vec![same_service_row(0), same_service_row(1)];

        assert_eq!(merge_records_by_display_name(rows, Deadline::after(Duration::ZERO)), Err(timed_out()));
    }

    #[test]
    fn merges_thirty_thousand_rows_of_one_contact_without_quadratic_work() {
        let rows: Vec<ImportRow> = (0..30_000).map(same_service_row).collect();
        let started = Instant::now();

        let merged = merge_records_by_display_name(rows, Deadline::for_import()).expect("merge is within its time");

        assert_eq!(merged[0].merged_source_ids.as_ref().map(Vec::len), Some(30_000));
        // Linear work takes milliseconds; the quadratic scan took seconds.
        assert!(started.elapsed() < Duration::from_secs(1), "merge took {:?}", started.elapsed());
    }
}
