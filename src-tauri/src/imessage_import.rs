//! Conversion of the external pager (iMessage) export into a beepers dataset.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::{
    beepers,
    contacts_settings::MAX_DATASET_RECORDS,
    json_import::{sha256_hex, INVALID_STRUCTURE},
};

fn trimmed_length_between(value: Option<&Value>, minimum: usize, maximum: usize) -> Option<String> {
    let trimmed = value?.as_str()?.trim();
    let length = trimmed.encode_utf16().count();
    (minimum..=maximum).contains(&length).then(|| trimmed.to_owned())
}

fn nullable_string(object: &Map<String, Value>, field: &str) -> bool {
    object.get(field).is_none_or(|value| value.is_null() || value.is_string())
}

/// Validates the external pager export and returns it with the fields the
/// conversion reads normalized (trimmed identifiers).
pub(crate) fn validated_imessage(value: &Value) -> Option<Value> {
    let data = value.as_object()?.get("datos")?.as_object()?;
    let users = data.get("usuarios")?.as_array()?;
    let teams = data.get("equipos")?.as_array()?;
    let memberships = match data.get("teamMemberships") {
        None => Vec::new(),
        Some(value) => value.as_array()?.clone(),
    };
    if [users.len(), teams.len(), memberships.len()].iter().any(|length| *length > MAX_DATASET_RECORDS) {
        return None;
    }

    let mut normalized_users = Vec::with_capacity(users.len());
    for user in users {
        let user = user.as_object()?;
        let mut normalized = user.clone();
        for field in ["id", "displayId", "department"] {
            normalized.insert(field.to_owned(), Value::String(trimmed_length_between(user.get(field), 1, 255)?));
        }
        if !user.get("textEnabled")?.is_boolean()
            || !["firstName", "surName", "userName", "position"].iter().all(|field| nullable_string(user, field))
        {
            return None;
        }
        normalized_users.push(Value::Object(normalized));
    }

    let mut normalized_teams = Vec::with_capacity(teams.len());
    for team in teams {
        let team = team.as_object()?;
        let mut normalized = team.clone();
        for field in ["id", "displayId", "name"] {
            normalized.insert(field.to_owned(), Value::String(trimmed_length_between(team.get(field), 1, 255)?));
        }
        normalized_teams.push(Value::Object(normalized));
    }

    let mut normalized_memberships = Vec::with_capacity(memberships.len());
    for membership in &memberships {
        let membership = membership.as_object()?;
        normalized_memberships.push(json!({
            "teamId": trimmed_length_between(membership.get("teamId"), 1, 255)?,
            "userId": trimmed_length_between(membership.get("userId"), 1, 255)?,
        }));
    }

    Some(json!({ "datos": {
        "usuarios": normalized_users,
        "equipos": normalized_teams,
        "teamMemberships": normalized_memberships,
    }}))
}

fn display_name(user: &Value) -> String {
    let parts = ["firstName", "surName"]
        .iter()
        .filter_map(|field| user[*field].as_str())
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    let name = parts.join(" ").trim().to_owned();
    if !name.is_empty() {
        return name;
    }
    match user["userName"].as_str().map(str::trim) {
        Some(user_name) if !user_name.is_empty() => user_name.to_owned(),
        _ => user["displayId"].as_str().unwrap_or_default().to_owned(),
    }
}

fn prefer_non_blank(current: Option<&str>, incoming: Option<&str>) -> Option<String> {
    match (current, incoming) {
        (Some(current), _) if !current.trim().is_empty() => Some(current.to_owned()),
        (_, Some(incoming)) if !incoming.trim().is_empty() => Some(incoming.to_owned()),
        _ => None,
    }
}

/// Converts the external pager export into a beepers dataset. Only users with
/// text enabled become imported beepers; users sharing a device number merge.
pub(crate) fn convert_imessage_export(source: &Value) -> Result<Value, String> {
    let data = &source["datos"];
    let all_users = data["usuarios"].as_array().map_or(&[][..], Vec::as_slice);
    let teams = data["equipos"].as_array().map_or(&[][..], Vec::as_slice);
    let memberships = data["teamMemberships"].as_array().map_or(&[][..], Vec::as_slice);

    let mut source_ids = HashSet::new();
    for user in all_users {
        if !source_ids.insert(user["id"].as_str().unwrap_or_default()) {
            return Err("El export de buscas contiene IDs de usuario duplicados.".to_owned());
        }
    }
    let team_ids = teams.iter().filter_map(|team| team["id"].as_str()).collect::<HashSet<_>>();
    let mut seen_memberships = HashSet::new();
    for membership in memberships {
        let (team_id, user_id) = (membership["teamId"].as_str().unwrap_or_default(), membership["userId"].as_str().unwrap_or_default());
        if !source_ids.contains(user_id) {
            return Err("El export de buscas contiene una membresía de equipo para un usuario desconocido.".to_owned());
        }
        if !team_ids.contains(team_id) {
            return Err("Las pertenencias a equipos deben referirse a equipos y buscas existentes.".to_owned());
        }
        if !seen_memberships.insert((team_id, user_id)) {
            return Err("Las pertenencias a equipos no pueden repetirse.".to_owned());
        }
    }

    let mut imported: Vec<Map<String, Value>> = Vec::new();
    let mut index_by_device: HashMap<String, usize> = HashMap::new();
    let mut imported_id_by_source: HashMap<&str, String> = HashMap::new();
    let mut used_ids = HashSet::new();

    for (index, user) in all_users.iter().filter(|user| user["textEnabled"] == Value::Bool(true)).enumerate() {
        let source_id = user["id"].as_str().unwrap_or_default();
        let device_number = user["displayId"].as_str().unwrap_or_default().trim().to_owned();
        if let Some(&existing_index) = index_by_device.get(&device_number.to_lowercase()) {
            let current = &mut imported[existing_index];
            let name = prefer_non_blank(current.get("name").and_then(Value::as_str), Some(&display_name(user)));
            let category = prefer_non_blank(current.get("category").and_then(Value::as_str), user["position"].as_str());
            current.insert("name".to_owned(), name.map_or(Value::Null, Value::String));
            match category {
                Some(category) => current.insert("category".to_owned(), Value::String(category)),
                None => current.remove("category"),
            };
            imported_id_by_source.insert(source_id, current["id"].as_str().unwrap_or_default().to_owned());
            continue;
        }

        let fingerprint = sha256_hex(source_id.as_bytes());
        let id = format!("ibsc_{}", &fingerprint[..8]);
        if !used_ids.insert(id.clone()) {
            return Err("El export de buscas contiene IDs que no se pueden importar de forma única.".to_owned());
        }
        imported_id_by_source.insert(source_id, id.clone());
        index_by_device.insert(device_number.to_lowercase(), imported.len());
        let mut record = Map::new();
        record.insert("id".to_owned(), Value::String(id));
        record.insert("deviceNumber".to_owned(), Value::String(device_number));
        record.insert("department".to_owned(), user["department"].clone());
        record.insert("name".to_owned(), Value::String(display_name(user)));
        if let Some(position) = user["position"].as_str().map(str::trim).filter(|position| !position.is_empty()) {
            record.insert("category".to_owned(), Value::String(position.to_owned()));
        }
        record.insert("sourceSheet".to_owned(), Value::String("iMessage".to_owned()));
        record.insert("sourceRow".to_owned(), Value::from(index + 1));
        record.insert("sourceFingerprint".to_owned(), Value::String(fingerprint));
        record.insert("sourceId".to_owned(), Value::String(source_id.to_owned()));
        imported.push(record);
    }

    let mut team_memberships = Vec::new();
    let mut seen_pairs = HashSet::new();
    for membership in memberships {
        let user_id = membership["userId"].as_str().unwrap_or_default();
        let team_id = membership["teamId"].as_str().unwrap_or_default();
        if let Some(beeper_id) = imported_id_by_source.get(user_id) {
            if seen_pairs.insert((team_id.to_owned(), beeper_id.clone())) {
                team_memberships.push(json!({ "teamId": team_id, "beeperId": beeper_id }));
            }
        }
    }

    beepers::validated_dataset(&json!({
        "version": "1.0.0",
        "records": [],
        "importedRecords": imported,
        "teams": teams.iter().map(|team| json!({
            "id": team["id"], "name": team["name"], "displayId": team["displayId"],
        })).collect::<Vec<_>>(),
        "teamMemberships": team_memberships,
    }))
    .map_err(|_| INVALID_STRUCTURE.to_owned())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn export() -> Value {
        json!({ "datos": {
            "usuarios": [
                { "id": "user-1", "displayId": "7001", "department": "Rayos", "firstName": "Ana", "surName": "Díaz", "position": "Técnica", "textEnabled": true, "extra": "kept" },
                { "id": "user-2", "displayId": "7002", "department": "UCI", "firstName": "Inactiva", "textEnabled": false }
            ],
            "equipos": [{ "id": "team-1", "displayId": "9001", "name": "Equipo UCI" }],
            "teamMemberships": [{ "teamId": "team-1", "userId": "user-1" }]
        }})
    }

    fn convert(value: &Value) -> Result<Value, String> {
        convert_imessage_export(&validated_imessage(value).unwrap())
    }

    #[test]
    fn converts_the_export_into_stable_imported_beepers() {
        let converted = convert(&export()).unwrap();
        let again = convert(&export()).unwrap();

        let imported = converted["importedRecords"].as_array().unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0]["deviceNumber"], "7001");
        assert_eq!(imported[0]["department"], "RAYOS");
        assert_eq!(imported[0]["name"], "Ana Díaz");
        assert_eq!(imported[0]["category"], "TÉCNICA");
        assert_eq!(imported[0]["sourceId"], "user-1");
        assert!(imported[0].get("extra").is_none());
        assert_eq!(imported[0]["id"], again["importedRecords"][0]["id"]);
        assert_eq!(converted["teams"], json!([{ "id": "team-1", "displayId": "9001", "name": "Equipo UCI" }]));
        assert_eq!(converted["teamMemberships"], json!([{ "teamId": "team-1", "beeperId": imported[0]["id"] }]));
    }

    #[test]
    fn merges_users_sharing_a_device_number() {
        let export = json!({ "datos": { "usuarios": [
            { "id": "a", "displayId": "7001", "department": "Rayos", "textEnabled": true },
            { "id": "b", "displayId": " 7001 ", "department": "Rayos", "firstName": "Luis", "position": "Jefe", "textEnabled": true }
        ], "equipos": [] }});

        let converted = convert(&export).unwrap();

        assert_eq!(converted["importedRecords"].as_array().unwrap().len(), 1);
        assert_eq!(converted["importedRecords"][0]["name"], "7001");
        assert_eq!(converted["importedRecords"][0]["category"], "JEFE");
    }

    #[test]
    fn rejects_memberships_for_unknown_users_or_teams() {
        let mut export = export();
        export["datos"]["teamMemberships"] = json!([{ "teamId": "team-1", "userId": "ghost" }]);
        assert!(convert(&export).unwrap_err().contains("usuario desconocido"));

        export["datos"]["teamMemberships"] = json!([{ "teamId": "ghost", "userId": "user-1" }]);
        assert!(convert(&export).is_err());
    }

    #[test]
    fn treats_absent_memberships_as_empty_but_rejects_null() {
        let mut export = export();
        export["datos"].as_object_mut().unwrap().remove("teamMemberships");
        assert_eq!(convert(&export).unwrap()["teamMemberships"], json!([]));

        export["datos"]["teamMemberships"] = Value::Null;
        assert!(validated_imessage(&export).is_none());
    }
}
