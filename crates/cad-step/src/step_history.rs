//! Optional application data in an AP242 product property. Geometry, local
//! tolerances and sewing permissions never come from the journal. Its hash
//! binds a single product shape, the representation (including units), and
//! the ordered topology identities. This is a consistency check, not a signature.
use crate::{
    step_interchange_v3::{MerkleCache, entity_digest_merkle_cached, refuse},
    step_part21::{Entity, MAX_INSTANCES, Value, call, name, refs},
};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD as BASE64};
use brep_core::Model;
use nurbs_core::Result;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

mod ledger;
const TAG: &str = "OSCAD_HISTORY/1";
const ITEM: &str = "DESCRIPTIVE_REPRESENTATION_ITEM";
const CHUNK: usize = 4096;
type Graph = BTreeMap<usize, Entity>;
struct Part {
    shape: usize,
    product: usize,
    rep: usize,
    context: usize,
}

fn entities<'a>(graph: &'a Graph, ty: &'a str) -> impl Iterator<Item = (usize, &'a [Value])> {
    graph.iter().filter_map(move |(&id, e)| match &e.value {
        Value::Call(t, a) if t == ty => Some((id, a.as_slice())),
        _ => None,
    })
}

fn part(g: &Graph) -> Result<Part> {
    let mut selected = None;
    for (_, link) in entities(g, "SHAPE_DEFINITION_REPRESENTATION") {
        let [Value::Ref(shape), Value::Ref(rep)] = link else {
            continue;
        };
        let ("PRODUCT_DEFINITION_SHAPE", [_, _, Value::Ref(product)]) = call(g, *shape)? else {
            continue;
        };
        let (
            "ADVANCED_BREP_SHAPE_REPRESENTATION" | "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
            [_, Value::List(_), Value::Ref(context)],
        ) = call(g, *rep)?
        else {
            continue;
        };
        if selected.is_some() || call(g, *product)?.0 != "PRODUCT_DEFINITION" {
            return Err(refuse("STEP history needs exactly one part"));
        }
        selected = Some(Part {
            shape: *shape,
            product: *product,
            rep: *rep,
            context: *context,
        });
    }
    selected.ok_or_else(|| refuse("STEP history has no represented part"))
}

fn digest(g: &Graph, part: &Part, payload: &str) -> Result<String> {
    let mut h = Sha256::new();
    h.update(TAG);
    let mut cache = MerkleCache::new();
    for root in [part.shape, part.rep] {
        h.update(entity_digest_merkle_cached(g, root, &mut cache)?);
    }
    // STEP entity numbers are local to the file. Walk references in a
    // deterministic order and bind names separately from the Merkle digest
    // (which deliberately excludes self-describing topology labels).
    let mut seen = BTreeSet::new();
    let mut pending = vec![part.rep];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let e = g
            .get(&id)
            .ok_or_else(|| refuse("Dangling STEP history target"))?;
        if let Value::Call(_, args) = &e.value
            && let Some(label) = name(args).filter(|s| s.starts_with("OSCAD_TOPO/"))
        {
            h.update((label.len() as u64).to_le_bytes());
            h.update(label.as_bytes());
        }
        refs(&e.value, &mut pending);
    }
    h.update((payload.len() as u64).to_le_bytes());
    h.update(payload);
    Ok(crate::step_interchange_v3::hex_bytes(&h.finalize()))
}

fn string(s: impl Into<String>) -> Value {
    Value::String(s.into())
}

pub(crate) fn append(g: &mut Graph, m: &Model, capacity: usize) -> Result<Vec<String>> {
    if !ledger::has_history(m) {
        return Ok(vec![]);
    }
    let omitted = || vec!["topology.history_omitted".into()];
    let Some(json) = ledger::encode(m)? else {
        return Ok(omitted());
    };
    let part = part(g)?;
    let encoded = BASE64.encode(json);
    let count = encoded.len().div_ceil(CHUNK);
    if g.len() + count + 3 > MAX_INSTANCES || encoded.len() + count * 128 + 512 > capacity {
        return Ok(omitted());
    }
    let hash = digest(g, &part, &encoded)?;
    let mut next = g.last_key_value().map_or(0, |(&id, _)| id);
    let mut emit = |ty: &str, args: Vec<Value>| {
        next += 1;
        g.insert(
            next,
            Entity {
                value: Value::Call(ty.into(), args),
            },
        );
        Value::Ref(next)
    };
    let mut items = Vec::new();
    for (i, chunk) in encoded.as_bytes().chunks(CHUNK).enumerate() {
        let s = std::str::from_utf8(chunk).expect("base64 is ASCII");
        items.push(emit(ITEM, vec![string(format!("{TAG}:{i}")), string(s)]));
    }
    let rep = emit(
        "REPRESENTATION",
        vec![string(TAG), Value::List(items), Value::Ref(part.context)],
    );
    let property = emit(
        "PROPERTY_DEFINITION",
        vec![string(TAG), string(hash), Value::Ref(part.product)],
    );
    emit("PROPERTY_DEFINITION_REPRESENTATION", vec![property, rep]);
    Ok(vec![])
}

fn property<'a>(g: &'a Graph, part: &Part) -> Result<(usize, &'a str)> {
    let mut props = entities(g, "PROPERTY_DEFINITION").filter(|(_, v)| name(v) == Some(TAG));
    let Some((property, [_, Value::String(hash), Value::Ref(product)])) = props.next() else {
        return Err(refuse("STEP history is missing its property"));
    };
    if props.next().is_some() || *product != part.product || hash.len() != 64 {
        return Err(refuse("Conflicting STEP history properties"));
    }
    let mut links = entities(g, "PROPERTY_DEFINITION_REPRESENTATION")
        .filter(|(_, v)| v.first() == Some(&Value::Ref(property)));
    let Some((_, [_, Value::Ref(rep)])) = links.next() else {
        return Err(refuse("Detached STEP history"));
    };
    if links.next().is_some() {
        return Err(refuse("Multiple STEP history representations"));
    }
    Ok((*rep, hash.as_str()))
}

fn chunks(g: &Graph, part: &Part, rep: usize) -> Result<String> {
    let mut reps = entities(g, "REPRESENTATION").filter(|(_, v)| name(v) == Some(TAG));
    let Some((id, [_, Value::List(items), Value::Ref(context)])) = reps.next() else {
        return Err(refuse("Missing STEP history representation"));
    };
    let limit = (ledger::BYTE_LIMIT * 4).div_ceil(3);
    if id != rep
        || *context != part.context
        || reps.next().is_some()
        || items.is_empty()
        || items.len() > limit.div_ceil(CHUNK)
    {
        return Err(refuse("Invalid STEP history representation"));
    }
    // Representation.items is a SET. The individual item names carry
    // sequence numbers, so reordering the physical rows is harmless.
    let mut chunks = vec![None; items.len()];
    for item in items {
        let Value::Ref(id) = item else {
            return Err(refuse("Expected a STEP history reference"));
        };
        let (ITEM, [Value::String(label), Value::String(data)]) = call(g, *id)? else {
            return Err(refuse("Expected a STEP history item"));
        };
        let i = label
            .strip_prefix(TAG)
            .and_then(|v| v.strip_prefix(':'))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n < items.len())
            .ok_or_else(|| refuse("Invalid STEP history index"))?;
        if label != &format!("{TAG}:{i}")
            || data.is_empty()
            || data.len() > CHUNK
            || (i + 1 < items.len() && data.len() != CHUNK)
            || chunks[i].replace(data.as_str()).is_some()
        {
            return Err(refuse("Duplicate or malformed STEP history item"));
        }
    }
    if entities(g, ITEM)
        .filter(|(_, v)| name(v).is_some_and(|s| s.starts_with("OSCAD_HISTORY/1:")))
        .count()
        != items.len()
    {
        return Err(refuse("Detached STEP history item"));
    }
    let data = chunks.into_iter().flatten().collect::<String>();
    if data.len() > limit {
        return Err(refuse("Oversized STEP history"));
    }
    Ok(data)
}

pub(crate) fn read(g: &Graph, model: &mut Model, preserved: bool) -> Result<bool> {
    if !g.values().any(|e|matches!(&e.value,Value::Call(t,a) if matches!(t.as_str(),ITEM|"PROPERTY_DEFINITION"|"REPRESENTATION") &&
        name(a).is_some_and(|s|s==TAG || s.starts_with("OSCAD_HISTORY/1:")))){
        return Ok(false)
    }
    if !preserved {
        return Err(refuse("Cannot bind STEP history without retained topology"));
    }
    let part = part(g)?;
    let (rep, hash) = property(g, &part)?;
    let payload = chunks(g, &part, rep)?;
    if digest(g, &part, &payload)? != hash {
        return Err(refuse("STEP history does not match the represented part"));
    }
    let data = BASE64
        .decode(payload)
        .map_err(|_| refuse("Malformed STEP history encoding"))?;
    let text = std::str::from_utf8(&data).map_err(|_| refuse("Invalid STEP history text"))?;
    ledger::restore(text, model)?;
    Ok(true)
}
