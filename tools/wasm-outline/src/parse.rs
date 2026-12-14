//! Record original bytes and type effects while validating the source module.
use super::{Result, leb};
use std::{collections::BTreeMap, ops::Range};
use wasmparser::{Encoding, Operator, Parser, Payload, ValType, ValidPayload, Validator};

// A compact three-bit digit per scalar type. Zero means no output. The
// corresponding WASM byte is 0x80 minus the digit.
fn scalar(v: ValType) -> Option<u8> {
    match v {
        ValType::I32 => Some(1),
        ValType::I64 => Some(2),
        ValType::F32 => Some(3),
        ValType::F64 => Some(4),
        _ => None,
    }
}

pub const LOCAL: u32 = 1 << 31;

#[derive(Clone, Copy, Default)]
pub struct Op {
    pub start: u32,
    // Local index or cheap instruction hash. A hash match only proposes a
    // candidate, which must still match every byte of a regenerated leaf.
    pub id: u32,
    pub inputs: u32,
    pub out: u8,
    len: u8,
    pub remaining: u16,
}
impl Op {
    pub fn range(self) -> Range<usize> {
        self.start as usize..self.start as usize + self.len as usize
    }
}
pub struct Module<'a> {
    pub ops: Vec<Op>,
    pub data: &'a [u8],
    pub sections: Vec<(u8, Range<usize>)>,
    pub bodies: Vec<Range<usize>>,
    pub types: BTreeMap<Vec<u8>, usize>,
    pub type_count: usize,
}

fn eligible(bytes: &[u8]) -> bool {
    // drop, scalar select, local.get, global.get/set, scalar loads and
    // stores, memory.size, constants and numeric ops. No local mutation,
    // control flow, calls, table changes, memory growth or stack switching.
    matches!(bytes[0],0x1a|0x1b|0x20|0x23|0x24|0x28..=0x3f|0x41..=0xc4)
        || (bytes[0] == 0xfc && bytes.get(1).is_some_and(|b| *b <= 11))
}

fn barrier(ops: &mut Vec<Op>) {
    if ops.last().is_some_and(|o| o.len > 0) {
        ops.push(Op::default());
    }
}

pub fn parse(data: &[u8]) -> Result<Module<'_>> {
    if data.len() > u32::MAX as usize {
        return Err("Module exceeds 32-bit addressing".into());
    }
    let mut validator = Validator::new();
    let mut allocs = Default::default();
    let mut module = Module {
        ops: vec![],
        data,
        sections: vec![],
        bodies: vec![],
        types: BTreeMap::new(),
        type_count: 0,
    };
    for item in Parser::new(0).parse_all(data) {
        let payload = item?;
        if let Payload::Version { encoding, .. } = payload
            && encoding != Encoding::Module
        {
            return Err("Only core WASM modules are supported".into());
        }
        if let Some((id, r)) = payload.as_section() {
            if id == 2 {
                return Err("The geometry kernel must be import-free".into());
            }
            module.sections.push((id, r));
        }
        if let Payload::TypeSection(ref table) = payload {
            module.type_count = table.count() as usize;
            for (i, t) in table.clone().into_iter_err_on_gc_types().enumerate() {
                let t = t?;
                let mut key = vec![0x60];
                if t.params()
                    .iter()
                    .chain(t.results())
                    .any(|&v| scalar(v).is_none())
                {
                    continue;
                }
                for part in [t.params(), t.results()] {
                    leb(part.len(), &mut key);
                    for &v in part {
                        key.push(0x80 - scalar(v).ok_or("Expected a scalar type")?);
                    }
                }
                module.types.entry(key).or_insert(i);
            }
        }
        let ValidPayload::Func(f, body) = validator.payload(&payload)? else {
            continue;
        };
        module.bodies.push(body.range());
        let mut f = f.into_validator(allocs);
        f.read_locals(&mut body.get_binary_reader())?;
        let mut reader = body.get_operators_reader()?;
        while !reader.eof() {
            let (op, at) = reader.read_with_offset()?;
            let bytes = &data[at..reader.original_position()];
            let arity = eligible(bytes)
                .then(|| op.operator_arity(&f.visitor(at)))
                .flatten();
            let mut inputs = 0;
            let mut ok = false;
            if let Some((n, push)) = arity
                && n <= 3
                && push <= 1
            {
                ok = true;
                for j in (0..n).rev() {
                    let t = f.get_operand_type(j as usize).flatten().and_then(scalar);
                    if let Some(digit) = t {
                        inputs = inputs * 8 + u32::from(digit);
                    } else {
                        ok = false;
                        break;
                    }
                }
            }
            f.op(at, &op)?;
            let pushes = arity.is_some_and(|(_, n)| n == 1);
            let out = if pushes {
                f.get_operand_type(0)
                    .flatten()
                    .and_then(scalar)
                    .unwrap_or(0)
            } else {
                0
            };
            if !ok || pushes && out == 0 || bytes.len() > 255 {
                barrier(&mut module.ops);
                continue;
            }
            let id = if let Operator::LocalGet { local_index } = op {
                if local_index >= LOCAL {
                    return Err("Local index overflow".into());
                }
                LOCAL | local_index
            } else {
                bytes
                    .iter()
                    .fold(5381u32, |h, b| h.wrapping_mul(33) ^ u32::from(*b))
                    & !LOCAL
            };
            module.ops.push(Op {
                start: at as u32,
                id,
                inputs,
                out,
                len: bytes.len() as u8,
                remaining: 0,
            });
        }
        allocs = f.into_allocations();
        barrier(&mut module.ops);
    }
    // Additional barrier-only modules must be validated too. FuncValidator::op
    // validates every instruction including the terminating end.
    let mut run = 0u16;
    for op in module.ops.iter_mut().rev() {
        run = if op.len > 0 { run.saturating_add(1) } else { 0 };
        op.remaining = run;
    }
    Ok(module)
}
