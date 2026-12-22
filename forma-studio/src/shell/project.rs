//! Compose shared Forma regions into named frames, retaining each region's local state.
use forma::form_document::{Document, Node, Properties, Value};
use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

thread_local! {
    static DOC_CACHE: RefCell<HashMap<String, HashMap<String, Document>>> = RefCell::new(HashMap::new());
}

fn json_to_value(value: &serde_json::Value) -> Value {
    match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            let num = n.as_f64().unwrap_or(0.0);
            Value::Number(if num.is_finite() { num } else { 0.0 })
        }
        serde_json::Value::String(s) => Value::Text(s.clone()),
        serde_json::Value::Array(items) => Value::List(items.iter().map(json_to_value).collect()),
        serde_json::Value::Object(map) => {
            let mut props = Properties::new();
            for (k, v) in map {
                props.insert(k.clone(), json_to_value(v));
            }
            Value::Object(props)
        }
    }
}

#[cfg(feature = "native")]
pub static PREVIEW_FILES: OnceLock<HashMap<String, String>> = OnceLock::new();

#[cfg(feature = "native")]
thread_local! {
    pub static PREVIEW_STATES: RefCell<Option<serde_json::Map<String, serde_json::Value>>> = const { RefCell::new(None) };
}

pub fn document(
    files_json: &str,
    entry_file: &str,
    state: &serde_json::Value,
) -> Result<Document, String> {
    #[cfg(feature = "native")]
    PREVIEW_STATES.with(|states| {
        if let Some(map) = states.borrow_mut().as_mut() {
            map.entry(entry_file).or_insert_with(|| state.clone());
        }
    });
    let mut doc = DOC_CACHE.with(|cache| -> Result<Document, String> {
        let mut cache = cache.borrow_mut();
        if let Some(by_files) = cache.get(entry_file) {
            if let Some(cached) = by_files.get(files_json) {
                return Ok(cached.clone());
            }
        }
        #[cfg(feature = "native")]
        let merged;
        #[cfg(feature = "native")]
        let files_json = if let Some(overrides) = PREVIEW_FILES.get() {
            let mut files: HashMap<String, String> =
                serde_json::from_str(files_json).map_err(|e| e.to_string())?;
            for (name, source) in &mut files {
                if let Some(updated) = overrides.get(name) {
                    source.clone_from(updated);
                }
            }
            merged = serde_json::to_string(&files).map_err(|e| e.to_string())?;
            merged.as_str()
        } else {
            files_json
        };
        let compiled = Document::from_ui_files_json(files_json, entry_file, "{}")?;
        let by_files = cache.entry(entry_file.to_owned()).or_default();
        if by_files.len() >= 128 {
            by_files.clear();
        }
        by_files.insert(files_json.to_owned(), compiled.clone());
        Ok(compiled)
    })?;
    if let Some(map) = state.as_object() {
        if doc.states.is_empty() {
            doc.states.push(Properties::new());
        }
        let root_state = &mut doc.states[0];
        for (k, v) in map {
            root_state.insert(k.clone(), json_to_value(v));
        }
    }
    Ok(doc)
}

pub fn document_json(
    files_json: &str,
    entry_file: &str,
    state_json: &str,
) -> Result<Document, String> {
    let state: serde_json::Value = if state_json.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(state_json).map_err(|e| format!("Invalid state JSON: {e}"))?
    };
    document(files_json, entry_file, &state)
}

fn nodes(node: &Node) -> usize {
    1 + node.children.iter().map(nodes).sum::<usize>()
}

fn outlet<'a>(node: &'a mut Node, key: &str, index: &mut usize) -> Option<(&'a mut Node, usize)> {
    let current = *index;
    *index += 1;
    if matches!(node.props.get("key"),Some(Value::Text(name)) if name==key) {
        return Some((node, current));
    }
    node.children
        .iter_mut()
        .find_map(|child| outlet(child, key, index))
}

pub fn mount(parent: &mut Document, key: &str, mut child: Document) -> Result<(), String> {
    let count = nodes(&parent.root);
    let (frame, start) = outlet(&mut parent.root, key, &mut 0)
        .ok_or_else(|| format!("Missing project frame {key}"))?;
    let end = start + nodes(frame);
    let size = nodes(&child.root);
    parent.states.resize_with(count, Default::default);
    child.states.resize_with(size, Default::default);
    parent.states.splice(start + 1..end, child.states);
    frame.children = vec![child.root];
    parent.definitions.extend(child.definitions);
    parent.images.extend(child.images);
    Ok(())
}

fn compose_layer(
    workspace: Document,
    panel: Document,
    window: [u32; 2],
    size: [f64; 2],
    position: [f64; 2],
    backdrop: Option<&str>,
) -> Result<Document, String> {
    use serde_json::json;
    let [width, height] = window;
    let [w, h] = size;
    let [left, top] = position;
    let state = json!({"windowWidth":width,"windowHeight":height,"panelWidth":w,"panelHeight":h,
        "backdrop":backdrop.is_some(),"backdropFill":backdrop.unwrap_or("#00000000"),
        "panelColumns":[left,w,"*"],"panelRows":[top,h,"*"]});
    static OVERLAY_FILES: OnceLock<String> = OnceLock::new();
    let files = OVERLAY_FILES.get_or_init(|| {
        json!({"WorkspaceOverlay.ui": include_str!("../../project/shell/WorkspaceOverlay.ui"),
            "PanelFill.component.ui":include_str!("../../project/shared/PanelFill.component.ui")})
        .to_string()
    });
    let mut root = document(files, "WorkspaceOverlay.ui", &state)?;
    mount(&mut root, "workspace", workspace)?;
    mount(&mut root, "popup", panel)?;
    Ok(root)
}

pub fn overlay(
    workspace: Document,
    panel: Document,
    window: [u32; 2],
    size: [f64; 2],
    position: [f64; 2],
) -> Result<Document, String> {
    compose_layer(workspace, panel, window, size, position, Some("#12111080"))
}

pub fn dropdown(
    workspace: Document,
    panel: Document,
    window: [u32; 2],
    size: [f64; 2],
    position: [f64; 2],
) -> Result<Document, String> {
    compose_layer(workspace, panel, window, size, position, Some("#00000000"))
}

pub fn floating(
    workspace: Document,
    panel: Document,
    window: [u32; 2],
    size: [f64; 2],
    position: [f64; 2],
) -> Result<Document, String> {
    compose_layer(workspace, panel, window, size, position, None)
}
