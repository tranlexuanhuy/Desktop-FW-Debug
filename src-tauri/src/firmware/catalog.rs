//! The chip and flashing method list in the shape the UI reads.

use super::chip::CHIPS;
use super::partition::layout_templates;
use super::tools::{find_tool, METHODS};
use serde_json::{json, Map, Value};

/// The catalog in the shape the UI reads.
pub fn catalog() -> Value {
    let mut all = Map::new();
    for chip in CHIPS {
        let mut templates = Map::new();
        for (name, parts) in layout_templates(chip) {
            templates.insert(name.into(), json!(parts));
        }
        all.insert(
            chip.key.into(),
            json!({
                "label": chip.label, "family": chip.family_name(), "flash": chip.flash,
                "base": chip.base, "boot": chip.boot, "chip_id": chip.chip_id, "methods": chip.methods(), "templates": templates,
            }),
        );
    }
    let mut methods = Map::new();
    for (key, label, exe, hint) in METHODS {
        methods.insert((*key).into(), json!({"label": label, "installed": find_tool(exe).is_some(), "hint": hint}));
    }
    json!({"chips": all, "methods": methods})
}
