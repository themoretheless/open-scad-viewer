//! STEP instance numbers are names. They need not start at one or be dense.
//! Bound storage by the number of records even for sparse or renumbered files.
use super::{BTreeMap, Entity, MAX_GRAPH_DEPTH, Result, refs, refuse};
use std::collections::BTreeSet;

struct Walk<'a> {
    entities: &'a BTreeMap<usize, Entity>,
    /// Empty for dense files, otherwise map each sorted external name to a slot.
    sparse: Vec<usize>,
    /// Zero for unseen, MAX for ancestors, one plus path height for completed nodes.
    states: Vec<u8>,
    scratch: Vec<usize>,
}
impl Walk<'_> {
    fn visit(&mut self, id: usize, depth: usize) -> Result<usize> {
        let missing = || refuse(format!("Missing reachable reference #{id}"));
        if depth > MAX_GRAPH_DEPTH {
            return Err(refuse("STEP reachable graph depth exceeds 64"));
        }
        let slot = if self.sparse.is_empty() {
            id
        } else {
            self.sparse.binary_search(&id).map_err(|_| missing())?
        };
        match self.states.get(slot).copied().ok_or_else(missing)? {
            u8::MAX => return Err(refuse("Cycle in reachable STEP graph")),
            0 => (),
            saved => {
                // Shared definitions can be reached from several nesting depths.
                let height = usize::from(saved) - 1;
                if depth + height > MAX_GRAPH_DEPTH {
                    return Err(refuse("STEP reachable graph depth exceeds 64"));
                }
                return Ok(height);
            }
        }
        self.states[slot] = u8::MAX;
        let entity = self.entities.get(&id).ok_or_else(missing)?;
        let base = self.scratch.len();
        refs(&entity.value, &mut self.scratch);
        let mut height = 0;
        for index in base..self.scratch.len() {
            height = height.max(self.visit(self.scratch[index], depth + 1)? + 1);
        }
        self.scratch.truncate(base);
        self.states[slot] = (height + 1) as u8;
        Ok(height)
    }
}

pub(crate) fn reachable(
    entities: &BTreeMap<usize, Entity>,
    roots: &[usize],
) -> Result<BTreeSet<usize>> {
    let high = entities.keys().next_back().copied().unwrap_or_default();
    let (sparse, slots) = if high <= entities.len().saturating_mul(2) {
        (Vec::new(), high + 1)
    } else {
        (entities.keys().copied().collect(), entities.len())
    };
    let mut walk = Walk {
        entities,
        sparse,
        states: vec![0; slots],
        scratch: Vec::new(),
    };
    for &id in roots {
        walk.visit(id, 0)?;
    }
    Ok(walk
        .states
        .iter()
        .enumerate()
        .filter_map(|(slot, &state)| {
            (state != 0).then(|| walk.sparse.get(slot).copied().unwrap_or(slot))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step_part21::{Value, parse_data};
    #[test]
    fn sparse_labels_preserved_including_maximum_portable_label() {
        let max = u32::MAX as usize;
        assert!(parse_data("#4294967296=A();").is_err());
        assert!(parse_data("#1=A(#4294967296);").is_err());
        let g = parse_data(&format!("#1=A(#{max},#3); #3=B(#{max}); #{max}=C();")).unwrap();
        assert_eq!(reachable(&g, &[1]).unwrap(), BTreeSet::from([1, 3, max]));
        assert!(reachable(&g, &[2]).is_err());
        let cyclic = parse_data(&format!("#1=A(#{max}); #{max}=C(#1);")).unwrap();
        assert!(reachable(&cyclic, &[1]).is_err());
    }
    #[test]
    fn a_shared_tail_cannot_hide_an_excessive_depth() {
        let mut g = BTreeMap::new();
        for id in 1..=MAX_GRAPH_DEPTH + 2 {
            let args = if id == 1 {
                vec![]
            } else {
                vec![Value::Ref(id - 1)]
            };
            g.insert(
                id,
                Entity {
                    value: Value::Call("A".into(), args),
                },
            );
        }
        let roots: Vec<_> = g.keys().copied().collect();
        assert!(reachable(&g, &roots[..MAX_GRAPH_DEPTH + 1]).is_ok());
        assert!(reachable(&g, &roots).is_err());
        assert!(reachable(&g, &[MAX_GRAPH_DEPTH + 2]).is_err());
    }
}
