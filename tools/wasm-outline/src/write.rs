//! Append definitions and replace byte ranges only inside original bodies.
use super::{Result, leb, parse::Module, select::Edits};
use wasmparser::BinaryReader;

pub fn encode(module: Module, edits: Edits) -> Result<Vec<u8>> {
    let bytes = module.data;
    let mut result = bytes[..8].to_owned();
    let mut sites = edits.sites.into_iter().peekable();
    for (id, range) in module.sections {
        let src = &bytes[range];
        let mut next = vec![];
        let contents = match id {
            1 | 3 | 10 => {
                let mut reader = BinaryReader::new(src, 0);
                let count = reader.read_var_u32()? as usize;
                let added = if id == 1 {
                    edits.new_types
                } else {
                    edits.new_functions
                };
                leb(count + added, &mut next);
                if id == 10 {
                    if count != module.bodies.len() {
                        return Err("Unexpected function count".into());
                    }
                    for body in &module.bodies {
                        let mut cursor = body.start;
                        let mut code = vec![];
                        while let Some((at, (len, call))) =
                            sites.next_if(|(start, _)| *start < body.end)
                        {
                            if at < cursor || len > body.end - at {
                                return Err("Invalid outline range".into());
                            }
                            code.extend_from_slice(&bytes[cursor..at]);
                            code.extend(call);
                            cursor = at + len;
                        }
                        code.extend_from_slice(&bytes[cursor..body.end]);
                        leb(code.len(), &mut next);
                        next.extend(code);
                    }
                    next.extend(&edits.bodies);
                } else {
                    next.extend_from_slice(&src[reader.original_position()..]);
                    next.extend(if id == 1 {
                        &edits.types
                    } else {
                        &edits.functions
                    });
                }
                &next[..]
            }
            _ => src,
        };
        result.push(id);
        leb(contents.len(), &mut result);
        result.extend_from_slice(contents);
    }
    if sites.next().is_some() {
        return Err("Unapplied outline edits".into());
    }
    Ok(result)
}
