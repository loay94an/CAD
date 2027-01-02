//! Bounded reader and writer for AutoCAD text .las layer-state exchange files.
//! DXF-style alternating group-code/value lines; distinct from binary LAS point-cloud files.

use crate::{Layer, LayerState, Lineweight};
use cadcraft_color::{Color, Rgb};

pub const MAX_LAS_FILE: usize = 4 << 20;
const MAX_LAS_LAYERS: usize = 4096;

fn valid_name(value: &str, what: &str) -> std::result::Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > 255 || value.chars().any(char::is_control) {
        return Err(format!("invalid {what} in .las file"));
    }
    Ok(())
}

fn parse_pairs(text: &str) -> std::result::Result<Vec<(i32, String)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.as_bytes().starts_with(b"LASF") {
        return Err("this is a LAS point-cloud file, not an AutoCAD layer-state .las file".into());
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() % 2 != 0 {
        return Err("incomplete .las group-code/value pair".into());
    }
    let (chunks, _) = lines.as_chunks::<2>();
    let mut pairs = Vec::with_capacity(chunks.len());
    for (index, chunk) in chunks.iter().enumerate() {
        let code = chunk[0].trim().parse::<i32>().map_err(|_| format!("invalid .las group code on line {}", index * 2 + 1))?;
        pairs.push((code, chunk[1].to_string()));
    }
    Ok(pairs)
}

fn parse_i32(value: &str, code: i32) -> std::result::Result<i32, String> {
    value.trim().parse::<i32>().map_err(|_| format!("invalid integer value for .las group {code}"))
}

fn transparency_from_las(value: i32) -> std::result::Result<u8, String> {
    if value == 0 {
        return Ok(0);
    }
    let packed = u32::try_from(value).map_err(|_| format!("unsupported .las transparency value {value}"))?;
    if packed & 0x0200_0000 == 0 {
        return Err(format!("unsupported .las transparency value {value}"));
    }
    let alpha = u8::try_from(packed & 0xff).map_err(|_| "invalid .las transparency alpha".to_string())?;
    let percent = (u16::from(255 - alpha) * 100 + 127) / 255;
    u8::try_from(percent.min(90)).map_err(|_| "invalid .las transparency percentage".into())
}

fn transparency_to_las(value: u8) -> u32 {
    if value == 0 {
        0
    } else {
        let alpha = 255u32.saturating_sub((u32::from(value) * 255 + 50) / 100);
        0x0200_0000 | alpha
    }
}

/// Parse one AutoCAD .las file. Optional true-colour and transparency groups are accepted;
/// legacy files that omit group 440 are supported. Unknown groups are rejected, not discarded.
pub fn layer_state_from_las_text(text: &str) -> std::result::Result<LayerState, String> {
    if text.len() > MAX_LAS_FILE {
        return Err("the .las file is too large".into());
    }
    let pairs = parse_pairs(text)?;
    if pairs.len() < 7 || pairs[0] != (0, "LAYERSTATEDICTIONARY".into()) || pairs[1] != (0, "LAYERSTATE".into()) {
        return Err("not an AutoCAD layer-state .las file".into());
    }
    let (code, name) = &pairs[2];
    if *code != 1 {
        return Err("missing .las layer-state name (group 1)".into());
    }
    valid_name(name, "layer-state name")?;
    let (code, value) = &pairs[3];
    if *code != 91 {
        return Err("missing .las restore mask (group 91)".into());
    }
    let mask = u32::try_from(parse_i32(value, 91)?).map_err(|_| "invalid .las restore mask".to_string())?;
    let (code, description) = &pairs[4];
    if *code != 301 {
        return Err("missing .las description (group 301)".into());
    }
    let (code, space) = &pairs[5];
    // Group 290 is present in legacy exports, but its LAS-specific meaning is not documented.
    // Accept only the verified zero value; do not infer that it is a model/paper-space flag.
    if *code != 290 || space.trim() != "0" {
        return Err("unsupported .las header group 290 value".into());
    }
    let (code, current) = &pairs[6];
    if *code != 302 {
        return Err("missing .las current layer (group 302)".into());
    }
    if !current.is_empty() {
        valid_name(current, "current layer name")?;
    }

    let mut layers = Vec::new();
    let mut index = 7;
    if pairs.get(index).is_some_and(|pair| pair == &(0, "0".into())) {
        index += 1;
    } else {
        return Err("missing .las header terminator (group 0)".into());
    }
    while index < pairs.len() {
        if pairs[index] == (0, "0".into()) {
            index += 1;
            continue;
        }
        if pairs[index].0 != 8 {
            return Err(format!("expected .las layer name (group 8), found group {}", pairs[index].0));
        }
        if layers.len() >= MAX_LAS_LAYERS {
            return Err(format!("the .las file exceeds the {MAX_LAS_LAYERS}-layer limit"));
        }
        let layer_name = pairs[index].1.clone();
        valid_name(&layer_name, "layer name")?;
        if layers.iter().any(|layer: &Layer| layer.name.eq_ignore_ascii_case(&layer_name)) {
            return Err(format!("duplicate layer {layer_name} in .las file"));
        }
        index += 1;

        let mut flags = None;
        let mut aci = None;
        let mut true_color = None;
        let mut lineweight = None;
        let mut linetype = None;
        let mut plot_style = None;
        let mut transparency = None;
        while index < pairs.len() && pairs[index].0 != 8 && pairs[index] != (0, "0".into()) {
            let (code, value) = &pairs[index];
            match *code {
                90 => flags = Some(parse_i32(value, 90)?),
                62 => aci = Some(parse_i32(value, 62)?),
                420 => {
                    let rgb = parse_i32(value, *code)?;
                    if !(0..=0x00ff_ffff).contains(&rgb) {
                        return Err(format!("invalid true colour in .las group {code}"));
                    }
                    let rgb = u32::try_from(rgb).map_err(|_| "invalid .las true colour".to_string())?;
                    true_color = Some(Rgb::from_u32(rgb));
                }
                370 => {
                    let raw = parse_i32(value, 370)?;
                    if !(-3..=211).contains(&raw) {
                        return Err(format!("unsupported .las lineweight value {raw}"));
                    }
                    let raw = i16::try_from(raw).map_err(|_| "invalid .las lineweight".to_string())?;
                    lineweight = Some(Lineweight::from_dxf(raw));
                }
                6 => {
                    if value.chars().any(char::is_control) {
                        return Err("invalid .las linetype name".into());
                    }
                    linetype = Some(value.clone());
                }
                2 => {
                    if value.chars().any(char::is_control) {
                        return Err("invalid .las plot-style name".into());
                    }
                    plot_style = Some(value.clone());
                }
                440 => transparency = Some(transparency_from_las(parse_i32(value, 440)?)?),
                300 if value.is_empty() => {}
                300 => return Err("colour-book layer colours (group 300) are not supported yet".into()),
                other => return Err(format!("unsupported .las layer group {other}; refusing to discard data")),
            }
            index += 1;
        }

        let flags = flags.ok_or_else(|| format!("layer {layer_name} has no flags (group 90)"))?;
        // Legacy community-documented bits: off, frozen, locked, plot, new-viewport-freeze.
        // Bit 5 (freeze in all viewports) and later bits are not represented by LayerState.
        if !(0..=31).contains(&flags) {
            return Err(format!("layer {layer_name} has unsupported flag bits {flags}"));
        }
        let aci = aci.ok_or_else(|| format!("layer {layer_name} has no colour (group 62)"))?;
        let aci_abs = aci.checked_abs().ok_or_else(|| format!("layer {layer_name} has invalid ACI colour {aci}"))?;
        if aci_abs == 0 || aci_abs > 255 {
            return Err(format!("layer {layer_name} has invalid ACI colour {aci}"));
        }
        let mut layer = Layer::new(&layer_name);
        layer.on = !(flags & 1 != 0 || aci < 0);
        layer.frozen = flags & 2 != 0;
        layer.locked = flags & 4 != 0;
        layer.plot = flags & 8 != 0;
        layer.vp_freeze_new = flags & 16 != 0;
        let aci = i16::try_from(aci_abs).map_err(|_| "invalid .las ACI colour".to_string())?;
        layer.color = true_color.map_or_else(|| Color::from_aci(aci), Color::True);
        layer.lineweight = lineweight.ok_or_else(|| format!("layer {layer_name} has no lineweight (group 370)"))?;
        layer.linetype = linetype.ok_or_else(|| format!("layer {layer_name} has no linetype (group 6)"))?;
        layer.plot_style = plot_style.unwrap_or_else(|| "Normal".into());
        layer.transparency = transparency.unwrap_or(0);
        layers.push(layer);
        if pairs.get(index).is_some_and(|pair| pair == &(0, "0".into())) {
            index += 1;
        }
    }
    if layers.is_empty() {
        return Err("the .las file contains no layer records".into());
    }
    Ok(LayerState { name: name.clone(), layers, mask, current: current.clone(), description: description.clone() })
}

/// Serialize one saved layer state to AutoCAD's text .las exchange format.
pub fn layer_state_to_las_text(state: &LayerState) -> std::result::Result<String, String> {
    if state.layers.is_empty() || state.layers.len() > MAX_LAS_LAYERS {
        return Err("a .las export must contain between 1 and 4096 layers".into());
    }
    valid_name(&state.name, "layer-state name")?;
    i32::try_from(state.mask).map_err(|_| "the .las restore mask exceeds the signed 32-bit range".to_string())?;
    if state.description.chars().any(char::is_control) {
        return Err("the .las format cannot preserve control characters in the state description".into());
    }
    if !state.current.is_empty() {
        valid_name(&state.current, "current layer name")?;
    }
    let mut layer_names = std::collections::HashSet::with_capacity(state.layers.len());
    for layer in &state.layers {
        valid_name(&layer.name, "layer name")?;
        if !layer_names.insert(layer.name.to_ascii_lowercase()) {
            return Err(format!("duplicate layer {} in .las export", layer.name));
        }
    }
    let mut out = String::new();
    let mut push = |code: i32, value: &str| {
        out.push_str(&format!("{code}\n{value}\n"));
    };
    push(0, "LAYERSTATEDICTIONARY");
    push(0, "LAYERSTATE");
    push(1, &state.name);
    push(91, &state.mask.to_string());
    push(301, &state.description);
    push(290, "0");
    push(302, &state.current);
    push(0, "0");
    for layer in &state.layers {
        valid_name(&layer.name, "layer name")?;
        if !layer.description.is_empty() {
            return Err(format!("layer {} has a description that .las cannot preserve", layer.name));
        }
        if layer.linetype.chars().any(char::is_control) || layer.plot_style.chars().any(char::is_control) {
            return Err(format!("layer {} has an invalid linetype or plot-style name", layer.name));
        }
        if layer.transparency > 90 {
            return Err(format!("layer {} has an unsupported transparency percentage", layer.name));
        }
        let mut flags = 0i32;
        if !layer.on {
            flags |= 1;
        }
        if layer.frozen {
            flags |= 2;
        }
        if layer.locked {
            flags |= 4;
        }
        if layer.plot {
            flags |= 8;
        }
        if layer.vp_freeze_new {
            flags |= 16;
        }
        push(8, &layer.name);
        push(90, &flags.to_string());
        let aci = layer.color.to_aci().abs();
        if !(1..=255).contains(&aci) {
            return Err(format!("layer {} has no exportable ACI colour", layer.name));
        }
        let signed_aci = if layer.on { aci } else { -aci };
        push(62, &signed_aci.to_string());
        if let Color::True(rgb) = layer.color {
            push(420, &rgb.to_u32().to_string());
        }
        push(370, &layer.lineweight.to_dxf().to_string());
        push(6, &layer.linetype);
        push(2, &layer.plot_style);
        push(440, &transparency_to_las(layer.transparency).to_string());
        push(0, "0");
    }
    if out.len() > MAX_LAS_FILE {
        return Err("the .las export is too large".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY_LAS: &str = "0\nLAYERSTATEDICTIONARY\n0\nLAYERSTATE\n1\nLAYERS OFF 1\n91\n1023\n301\n\n290\n0\n302\nA-DEMO\n0\n0\n8\nA-DEMO\n90\n8\n62\n230\n370\n35\n6\nDASHED2\n2\nColor_230\n0\n0\n8\nM-HVAC-EQPT\n90\n10\n62\n220\n370\n-3\n6\nContinuous\n2\nColor_220\n0\n0\n8\nS-GRID-TXT\n90\n8\n62\n7\n370\n0\n6\nContinuous\n2\nColor_7\n0\n0\n";
    // Three-layer, pre-2018 AutoCAD-exported sample reproduced in the Autodesk community forum thread:
    // https://forums.autodesk.com/t5/autocad-forum/deciphering-the-layer-state-file-las-and-its-mapping/td-p/7280155
    const AUTOCAD_2016_LAS: &str = r#"0
LAYERSTATEDICTIONARY
0
LAYERSTATE
1
ExampleLAS
91
2047
301

290
0
302
0
0
0
8
C-ANNO
90
8
62
2
370
-3
6
Continuous
2
Color_2
440
0
0
0
8
Defpoints
90
2
62
9
370
-3
6
Continuous
2
Color_9
440
0
0
0
8
0
90
8
62
7
370
-3
6
Continuous
2
Color_7
440
0
0
0
"#;
    const TRANSPARENCY_LAS: &str = "0\nLAYERSTATEDICTIONARY\n0\nLAYERSTATE\n1\nNARA\n91\n2047\n301\n\n290\n0\n302\nWALLS\n0\n0\n8\nWALLS\n90\n8\n62\n3\n370\n-3\n6\nCONTINUOUS\n2\nNormal\n440\n0\n0\n0\n";

    #[test]
    fn reads_a_real_world_autocad_2016_community_sample() {
        let state = layer_state_from_las_text(AUTOCAD_2016_LAS).unwrap_or_default();
        assert_eq!(state.name, "ExampleLAS");
        assert_eq!(state.mask, 2047);
        assert_eq!(state.current, "0");
        assert_eq!(state.layers.len(), 3);
        assert_eq!(state.layers[0].name, "C-ANNO");
        assert_eq!(state.layers[0].color, Color::Index(2));
        assert!(state.layers[0].plot);
        assert_eq!(state.layers[1].name, "Defpoints");
        assert!(state.layers[1].frozen);
        assert_eq!(state.layers[2].name, "0");
    }

    #[test]
    fn reads_legacy_files_without_transparency_group() {
        let state = layer_state_from_las_text(LEGACY_LAS).unwrap_or_default();
        assert_eq!(state.name, "LAYERS OFF 1");
        assert_eq!(state.layers.len(), 3);
        assert_eq!(state.layers[0].color, Color::Index(230));
        assert_eq!(state.layers[0].lineweight, Lineweight::Mm100(35));
        assert!(state.layers[1].frozen);
        assert!(!state.layers[1].locked);
        assert_eq!(state.current, "A-DEMO");
    }

    #[test]
    fn reads_files_with_explicit_opaque_transparency() {
        let state = layer_state_from_las_text(TRANSPARENCY_LAS).unwrap_or_default();
        assert_eq!(state.layers[0].transparency, 0);
    }

    #[test]
    fn round_trips_native_las_text() {
        let mut layer = Layer::new("Walls");
        layer.color = Color::True(Rgb(20, 40, 60));
        layer.on = false;
        layer.frozen = true;
        layer.lineweight = Lineweight::Mm100(35);
        layer.transparency = 35;
        let state = LayerState::new("Presentation", vec![layer], "Walls");
        let text = layer_state_to_las_text(&state).unwrap_or_default();
        let decoded = layer_state_from_las_text(&text).unwrap_or_default();
        assert_eq!(decoded, state);
    }

    #[test]
    fn rejects_duplicate_layer_names_on_export() {
        let first = Layer::new("Walls");
        let second = Layer::new("walls");
        let state = LayerState::new("Duplicate", vec![first, second], "");
        assert!(layer_state_to_las_text(&state).is_err_and(|e| e.contains("duplicate layer")));
    }

    #[test]
    fn accepts_crlf_and_whitespace_in_numeric_fields() {
        let text = LEGACY_LAS.replace('\n', "\r\n").replace("290\r\n0", " 290 \r\n 0 ");
        let state = layer_state_from_las_text(&text).unwrap_or_default();
        assert_eq!(state.layers.len(), 3);
    }

    #[test]
    fn layer_state_names_use_character_count_not_utf8_byte_count() {
        assert!(valid_name(&"و".repeat(200), "layer-state name").is_ok());
        assert!(valid_name(&"و".repeat(256), "layer-state name").is_err());
        assert!(valid_name("   ", "layer-state name").is_err());
    }

    #[test]
    fn rejects_legacy_las_viewport_freeze_bit_not_represented_by_layer_state() {
        let text = AUTOCAD_2016_LAS.replace("90\n8", "90\n40");
        assert!(layer_state_from_las_text(&text).is_err_and(|error| error.contains("unsupported flag bits")));
    }

    #[test]
    fn rejects_unverified_nonzero_header_group_290() {
        let text = AUTOCAD_2016_LAS.replace("290\n0", "290\n1");
        assert!(layer_state_from_las_text(&text).is_err_and(|error| error.contains("group 290")));
    }

    #[test]
    fn rejects_odd_group_code_value_line_count() {
        assert!(parse_pairs("0\nLAYERSTATEDICTIONARY\n1").is_err());
    }

    #[test]
    fn refuses_point_cloud_and_unknown_groups() {
        assert!(layer_state_from_las_text("LASF\0\0\0").is_err());
        let unknown = LEGACY_LAS.replace("6\nDASHED2", "999\nunknown\n6\nDASHED2");
        assert!(layer_state_from_las_text(&unknown).is_err_and(|e| e.contains("group 999")));
    }
}
