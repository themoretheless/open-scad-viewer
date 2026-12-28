//! Choose disjoint profitable sequences. Hashes only group proposals. The
//! relocated code and the stack signatures must match byte for byte.
use super::{
    leb,
    parse::{LOCAL, Module, Op},
};
use std::{cmp::Reverse, collections::BTreeMap};

const WINDOWS: [usize; 21] = [
    90, 72, 56, 44, 34, 26, 21, 18, 16, 14, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2,
];
// One value at most. An x64 engine has two registers for integer results and passes the
// third over the stack. In Node 20 on Windows a pointer returned that way trapped every SVG
// request, while arm64 and newer x64 engines were fine. The compiler itself never returns
// several values, so an engine sees them only from here.
const MAX_RESULTS: usize = 1;
const MAX_LOCALS: usize = 12;
const MAX_ARGS: usize = 16;
type Site = (usize, Vec<u8>);
#[derive(Default)]
pub struct Edits {
    pub sites: BTreeMap<usize, Site>,
    pub types: Vec<u8>,
    pub functions: Vec<u8>,
    pub bodies: Vec<u8>,
    pub new_functions: usize,
    pub new_types: usize,
}

#[derive(PartialEq, Eq)]
struct Leaf {
    signature: Vec<u8>,
    body: Vec<u8>,
}

// Stack inputs from before the window become the first parameters of the
// leaf. Distinct local.get indices follow, in first-use order. Hoisting
// local reads is valid because the window cannot write a local or call out.
fn leaf(module: &Module, ops: &[Op]) -> Option<(Leaf, Vec<u8>)> {
    let mut args = vec![];
    let mut stack = vec![];
    let mut locals = vec![];
    let mut values = vec![];
    let mut call = vec![];
    for op in ops {
        let mut inputs = op.inputs;
        while inputs != 0 {
            let digit = inputs as u8 & 7;
            if let Some(actual) = stack.pop() {
                if actual != digit {
                    return None;
                }
            } else {
                args.push(digit);
            }
            inputs >>= 3;
        }
        if op.out != 0 {
            stack.push(op.out);
        }
        if op.id >= LOCAL && !locals.contains(&op.id) {
            call.extend_from_slice(&module.data[op.range()]);
            locals.push(op.id);
            values.push(op.out);
        }
    }
    if stack.len() > MAX_RESULTS || args.len() + locals.len() > MAX_ARGS {
        return None;
    }
    let mut signature = vec![0x60, (args.len() + locals.len()) as u8];
    signature.extend(args.iter().rev().chain(&values).map(|digit| 0x80 - digit));
    signature.push(stack.len() as u8);
    signature.extend(stack.iter().map(|digit| 0x80 - digit));
    let mut body = vec![0]; // No additional locals.
    for i in 0..args.len() {
        body.extend([0x20, i as u8]);
    }
    for op in ops {
        if op.id >= LOCAL {
            let index = args.len() + locals.iter().position(|&x| x == op.id)?;
            body.extend([0x20, index as u8]);
        } else {
            body.extend_from_slice(&module.data[op.range()]);
        }
    }
    body.push(0x0b);
    Some((Leaf { signature, body }, call))
}

// Normalize local indices so equivalent snippets in different functions
// can share a leaf. Do not allocate a candidate body during this scan.
fn hash(ops: &[Op]) -> Option<u64> {
    let mut locals = [0u32; MAX_LOCALS];
    let mut count = 0;
    let mut stack = 0u32;
    let mut h = 0xcbf29ce484222325u64;
    for op in ops {
        let mut id = op.id;
        if id >= LOCAL {
            let j = locals[..count]
                .iter()
                .position(|&x| x == id)
                .unwrap_or(count);
            if j == count {
                if j == MAX_LOCALS {
                    return None;
                }
                locals[j] = id;
                count += 1;
            }
            id = (j as u32) | LOCAL;
        }
        let pops = (32 - op.inputs.leading_zeros()).div_ceil(3);
        stack = stack.saturating_sub(pops) + u32::from(op.out != 0);
        h = h.wrapping_mul(1099511628211)
            ^ ((id as u64) << 32 | (op.inputs as u64) << 3 | op.out as u64);
    }
    (stack as usize <= MAX_RESULTS).then_some(h)
}

fn groups(ops: &[Op], n: usize, candidates: &mut Vec<(u64, u32)>) -> Vec<(usize, usize)> {
    candidates.clear();
    for (i, op) in ops.iter().enumerate() {
        if usize::from(op.remaining) < n {
            continue;
        }
        if ops[i + n - 1].range().end - op.range().start < 9 {
            continue;
        }
        if let Some(h) = hash(&ops[i..i + n]) {
            candidates.push((h, i as u32));
        }
    }
    candidates.sort_unstable();
    let mut result = vec![];
    let mut left = 0;
    while left < candidates.len() {
        let mut right = left + 1;
        while right < candidates.len() && candidates[right].0 == candidates[left].0 {
            right += 1;
        }
        if right - left >= 2 {
            result.push((left, right));
        }
        left = right;
    }
    result.sort_unstable_by_key(|&(i, j)| (Reverse(j - i), i));
    result
}

fn leb_size(value: usize) -> usize {
    (usize::BITS - value.leading_zeros()).max(1).div_ceil(7) as usize
}

fn accept(module: &mut Module, sites: &[(u64, u32)], n: usize, edits: &mut Edits) -> usize {
    let mut accepted = vec![];
    let mut template = None;
    let mut end = 0;
    let mut benefit = 0;
    let mut id = vec![0x10];
    leb(module.bodies.len() + edits.new_functions, &mut id);
    for &(_, index) in sites {
        let i = index as usize;
        if i < end || usize::from(module.ops[i].remaining) < n {
            continue;
        }
        let Some((t, mut call)) = leaf(module, &module.ops[i..i + n]) else {
            continue;
        };
        if let Some(orig) = &template {
            if *orig != t {
                continue;
            }
        } else {
            template = Some(t);
        }
        let size = module.ops[i + n - 1].range().end - module.ops[i].range().start;
        call.extend(&id);
        if call.len() >= size {
            continue;
        }
        benefit += size - call.len();
        end = i + n;
        accepted.push((i, call, size));
    }
    let Some(t) = template else {
        return 0;
    };
    let next = module.type_count + edits.new_types;
    // The index stays fixed after append. Count its actual length, the
    // body prefix, and a new type only on first use of its signature.
    let (ty, type_cost) = module
        .types
        .get(&t.signature)
        .map_or((next, t.signature.len()), |&i| (i, 0));
    let cost = t.body.len() + leb_size(t.body.len()) + leb_size(ty) + type_cost;
    if accepted.len() < 2 || benefit <= cost {
        return 0;
    }
    let index = module.types.entry(t.signature.clone()).or_insert_with(|| {
        edits.types.extend(&t.signature);
        edits.new_types += 1;
        next
    });
    leb(*index, &mut edits.functions);
    leb(t.body.len(), &mut edits.bodies);
    edits.bodies.extend(t.body);
    edits.new_functions += 1;
    for (i, call, size) in accepted {
        let at = module.ops[i].range().start;
        edits.sites.insert(at, (size, call));
        for op in &mut module.ops[i..i + n] {
            op.remaining = 0;
        }
        // Invalidate every window that straddles a selected site.
        for (k, item) in module.ops[..i]
            .iter_mut()
            .rev()
            .take(WINDOWS[0])
            .enumerate()
        {
            if item.remaining == 0 {
                break;
            }
            item.remaining = (k + 1) as u16;
        }
    }
    benefit - cost
}

pub fn choose(module: &mut Module, target: usize) -> Edits {
    let mut edits = Edits::default();
    let mut saved = 0;
    let mut candidates = vec![];
    for n in WINDOWS {
        for (left, right) in groups(&module.ops, n, &mut candidates) {
            saved += accept(module, &candidates[left..right], n, &mut edits);
            // Leave room for three section counts and length prefixes.
            // Stop here to avoid adding unnecessary calls in hot kernels.
            if saved >= target.saturating_add(64) {
                return edits;
            }
        }
    }
    edits
}

#[test]
fn prefix_sizes_match_encoding_across_indices() {
    for n in [
        0,
        1,
        100,
        126,
        127,
        128,
        129,
        16383,
        16384,
        2_097_151,
        2_097_152,
        u32::MAX as usize,
    ] {
        let mut out = vec![];
        leb(n, &mut out);
        assert_eq!(leb_size(n), out.len());
    }
}
