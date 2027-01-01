//! A bounded, versioned interchange format for saved layer states.

use crate::LayerState;
use serde::{Deserialize, Serialize};

/// Maximum size of a saved layer-state file, in bytes.
pub const MAX_LAYER_STATE_FILE: usize = 4 << 20;
/// Maximum number of named states in one interchange file.
pub const MAX_LAYER_STATES: usize = 1024;

const FILE_MARKER: &str = "cadcraftLayerStateFile";
const FILE_VERSION: u64 = 1;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayerStateFile {
    #[serde(rename = "cadcraftLayerStateFile")]
    version: u64,
    states: Vec<LayerState>,
}

/// Validate the names and count shared by layer-state file import and export.
fn validate(states: &[LayerState]) -> std::result::Result<(), String> {
    if states.is_empty() {
        return Err("the layer state file contains no states".into());
    }
    if states.len() > MAX_LAYER_STATES {
        return Err(format!("the layer state file has more than {MAX_LAYER_STATES} states"));
    }
    for (i, state) in states.iter().enumerate() {
        let name = state.name.trim();
        // Saved files may contain AutoCAD-generated anonymous names such as "*A1".
        // Do not apply the stricter interactive prompt-name rules to round-tripped records.
        if name.is_empty() || name.len() > 255 || name.chars().any(char::is_control) {
            return Err(format!("invalid layer state name at item {}", i + 1));
        }
        if states[..i].iter().any(|other| other.name.trim().eq_ignore_ascii_case(name)) {
            return Err(format!("duplicate layer state name `{name}`"));
        }
    }
    Ok(())
}

/// Serialize saved layer states to CADCraft's versioned JSON interchange format.
pub fn layer_states_to_file_text(states: &[LayerState]) -> std::result::Result<String, String> {
    validate(states)?;
    let file = LayerStateFile { version: FILE_VERSION, states: states.to_vec() };
    let text = serde_json::to_string_pretty(&file).map_err(|e| format!("could not write layer state file: {e}"))?;
    if text.len() > MAX_LAYER_STATE_FILE {
        return Err("the layer state file is too large".into());
    }
    Ok(text)
}

/// Read a versioned CADCraft layer-state file. Layer properties and unknown mask bits are kept.
pub fn layer_states_from_file_text(text: &str) -> std::result::Result<Vec<LayerState>, String> {
    if text.len() > MAX_LAYER_STATE_FILE {
        return Err("the layer state file is too large".into());
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("not a CADCraft layer state file: {e}"))?;
    match value.get(FILE_MARKER).and_then(serde_json::Value::as_u64) {
        Some(FILE_VERSION) => {}
        Some(version) => return Err(format!("layer state file version {version} is newer than this CADCraft reads")),
        None => return Err(format!("not a CADCraft layer state file (no `{FILE_MARKER}`)")),
    }
    let file: LayerStateFile = serde_json::from_value(value).map_err(|e| format!("bad layer state file: {e}"))?;
    validate(&file.states)?;
    Ok(file.states)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layer;

    fn sample() -> Vec<LayerState> {
        let mut layer = Layer::new("Walls");
        layer.color = cadcraft_color::Color::Index(3);
        layer.frozen = true;
        let mut state = LayerState::new("Presentation", vec![layer], "Walls");
        state.mask = LayerState::ALL | (1 << 20);
        state.description = "Keep unknown mask bits and layer metadata".into();
        vec![state, LayerState::new("Working", vec![Layer::new("0")], "0")]
    }

    #[test]
    fn layer_state_file_round_trips_every_saved_field() {
        let states = sample();
        let text = layer_states_to_file_text(&states).unwrap_or_default();
        assert!(!text.is_empty());
        let read = layer_states_from_file_text(&text).unwrap_or_default();
        assert_eq!(read, states);
    }

    #[test]
    fn layer_state_file_rejects_missing_marker_and_newer_versions() {
        assert!(layer_states_from_file_text(r#"{"states":[]}"#).is_err());
        assert!(layer_states_from_file_text(r#"{"cadcraftLayerStateFile":2,"states":[]}"#).is_err_and(|e| e.contains("newer")));
    }

    #[test]
    fn layer_state_file_rejects_duplicate_or_invalid_names() {
        let duplicate = vec![LayerState::new("A", vec![], ""), LayerState::new("a", vec![], "")];
        assert!(layer_states_to_file_text(&duplicate).is_err());
        let invalid = vec![LayerState::new("Bad\nName", vec![], "")];
        assert!(layer_states_to_file_text(&invalid).is_err());
        let anonymous = vec![LayerState::new("*A1", vec![], "")];
        assert!(layer_states_to_file_text(&anonymous).is_ok());
    }

    #[test]
    fn layer_state_file_rejects_empty_and_oversized_inputs() {
        assert!(layer_states_to_file_text(&[]).is_err());
        assert!(layer_states_from_file_text(&" ".repeat(MAX_LAYER_STATE_FILE + 1)).is_err());
    }
}
