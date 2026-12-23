//! An immutable source and a bounded log of edits to its feature graph.
//! Reordering and deletion are recorded as changes, so Undo works for
//! changes to the tree as well as changes to individual dimensions.
use super::*;
use plan::{Plan, Revision};
mod digest;
mod placement;
mod plan;
mod rebind;

const FORMAT: &str = "direct-brep/1";
const MAX_EVENTS: usize = 64;
const MAX_BYTES: usize = 6 * 1024 * 1024;

fn invalid_record(message: &'static str) -> bridge_codec::Error {
    bridge_codec::Error::new("BREP_DIRECT_HISTORY_INVALID", message)
}

struct Journal {
    source: Value,
    stock: Model,
    frame: Option<placement::Matrix>,
    root: String,
    initial: String,
    cursor: usize,
    events: Vec<Value>,
}
fn size(v: &Value) -> Result<()> {
    if value_codec::to_string(v)
        .map_err(|e| input(e.to_string()))?
        .len()
        > MAX_BYTES
    {
        return Err(input("A direct history document must fit in 6 MiB"));
    }
    Ok(())
}

impl Journal {
    fn new(source: Value) -> Result<Self> {
        size(&source)?;
        let (source, stock, frame) = placement::source(source)?;
        let initial = if let Some(matrix) = frame {
            digest::body(&placement::place(&stock, matrix)?)?
        } else {
            digest::body(&stock)?
        };
        let root = digest::hash("source", &source, &initial)?;
        Ok(Self {
            source,
            stock,
            frame,
            root,
            initial,
            cursor: 0,
            events: vec![],
        })
    }
    fn read(doc: &Value) -> Result<Self> {
        require_exact_fields(
            doc,
            &["format", "source", "root", "cursor", "events"],
            "Direct history",
        )?;
        size(doc)?;
        let cursor: usize = field(doc, "cursor")?;
        let events = bridge_codec::array_field(doc, "events")?;
        if doc["format"].as_str() != Some(FORMAT)
            || events.len() > MAX_EVENTS
            || cursor > events.len()
        {
            return Err(invalid_record(
                "Unsupported direct history version, event count or cursor",
            ));
        }
        let mut journal = Self::new(doc["source"].clone())?;
        if doc["root"].as_str() != Some(journal.root.as_str()) {
            return Err(invalid_record(
                "Direct history source or numeric contract changed",
            ));
        }
        let mut chain = &journal.root[..];
        let mut plan = Plan::default();
        for row in events {
            require_exact_fields(
                row,
                &["change", "digest", "resultHash"],
                "Direct history event",
            )?;
            let hash = row["resultHash"]
                .as_str()
                .filter(|s| s.len() == 64 && s.bytes().all(|x| x.is_ascii_hexdigit()))
                .ok_or_else(|| invalid_record("Missing direct edit result hash"))?;
            let next = digest::hash(chain, &row["change"], hash)?;
            chain = row["digest"]
                .as_str()
                .ok_or_else(|| invalid_record("Missing event digest"))?;
            if next != chain {
                return Err(invalid_record("Direct history event or result changed"));
            }
            plan.apply(&row["change"])?;
        }
        journal.cursor = cursor;
        journal.events = events.clone();
        Ok(journal)
    }
    fn plan(&self) -> Result<Plan> {
        let mut plan = Plan::default();
        for row in &self.events[..self.cursor] {
            plan.apply(&row["change"])?
        }
        Ok(plan)
    }
    fn fingerprint(&self, key: &str, initial: &str) -> String {
        self.events[..self.cursor]
            .last()
            .and_then(|v| v[key].as_str())
            .unwrap_or(initial)
            .to_owned()
    }
    fn replay(&self) -> Result<Revision> {
        let state = self.rebuild(&self.plan()?)?;
        if self.fingerprint("resultHash", &self.initial) != state.hash {
            return Err(invalid_record(
                "Rebuilding the direct history produced different geometry or identities",
            ));
        }
        Ok(state)
    }
    fn commit(&mut self, state: &Revision, change: Value) -> Result<Revision> {
        if self.cursor >= MAX_EVENTS {
            return Err(input("The direct journal has reached 64 events"));
        }
        if change.get("dependents").is_some() {
            return Err(input("The kernel finds the steps that a revision moves"));
        }
        let mut change = state.normalize(change)?;
        let before = self.plan()?;
        let mut plan = self.plan()?;
        plan.apply(&change)?;
        let next = match self.rebuild(&plan) {
            Err(error) if error.code == "BREP_DIRECT_SELECTION_STALE" && change["type"].as_str() == Some("revise") => {
                // Report the lost selection itself when the revised body has no counterpart for it.
                let moved = rebind::dependents(&before, state, &self.stock, &change).map_err(|_| error)?;
                change["dependents"] = json!(moved);
                plan = before;
                plan.apply(&change)?;
                self.rebuild(&plan)?
            }
            result => result?,
        };
        let digest = digest::hash(&self.fingerprint("digest", &self.root), &change, &next.hash)?;
        self.events.truncate(self.cursor);
        self.events
            .push(json!({"change":change,"digest":digest,"resultHash":next.hash}));
        self.cursor += 1;
        Ok(next)
    }
    fn output(self, state: Revision) -> Result<Value> {
        let doc = json!({"format":FORMAT,"source":self.source,"root":self.root,"cursor":self.cursor,"events":self.events});
        size(&doc)?;
        Ok(
            json!({"document":doc,"model":encode(state.model)?,"steps":state.steps,"resultHash":state.hash}),
        )
    }
}

pub(in crate::direct) fn run(v: Value) -> Result<Value> {
    let action = v["action"]
        .as_str()
        .ok_or_else(|| input("Direct history requires an action"))?;
    if action == "create" {
        require_exact_fields(&v, &["op", "action", "model"], "Create direct history")?;
        let journal = Journal::new(v["model"].clone())?;
        let state = journal.replay()?;
        return journal.output(state);
    }
    let mut keys = vec!["op", "action", "document"];
    if v.get("current").is_some() {
        keys.push("current")
    }
    match action {
        "place" => keys.push("matrix"),
        "commit" => keys.push("change"),
        "checkout" => keys.push("cursor"),
        "undo" | "redo" | "replay" => {}
        _ => return Err(input("Unsupported direct history action")),
    }
    require_exact_fields(&v, &keys, "Edit direct history")?;
    let mut journal = Journal::read(&v["document"])?;
    let state = journal.replay()?;
    if v.get("current").is_some() {
        let expected: Model = field(&v, "current")?;
        checked(&expected)?;
        if expected != state.model {
            return Err(bridge_codec::Error::new(
                "BREP_DIRECT_HISTORY_STALE",
                "The selected body changed since the last direct edit",
            ));
        }
    }
    let next = match action {
        "place" => return journal.relocate(field(&v, "matrix")?),
        "commit" => journal.commit(&state, v["change"].clone())?,
        "replay" => state,
        _ => {
            let cursor = match action {
                "undo" => journal
                    .cursor
                    .checked_sub(1)
                    .ok_or_else(|| input("Nothing to undo"))?,
                "redo" => journal.cursor + 1,
                _ => field(&v, "cursor")?,
            };
            if cursor > journal.events.len() {
                return Err(input("Direct history cursor out of range"));
            }
            journal.cursor = cursor;
            journal.replay()?
        }
    };
    journal.output(next)
}
