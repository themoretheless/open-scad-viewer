use super::*;

fn append(bytes: &mut Vec<u8>, id: u8, payload: &[u8]) {
    bytes.push(id);
    leb(payload.len(), bytes);
    bytes.extend_from_slice(payload);
}

// Different local indices and stack inputs, repeated operators separated
// by local writes. None of the latter may be moved inside a helper.
fn input(count: usize) -> Vec<u8> {
    let mut bytes = b"\0asm\x01\0\0\0".to_vec();
    append(&mut bytes, 1, &[1, 0x60, 2, 0x7f, 0x7f, 1, 0x7f]);
    let mut functions = vec![];
    leb(count, &mut functions);
    let mut code = functions.clone();
    functions.resize(functions.len() + count, 0);
    append(&mut bytes, 3, &functions);
    for index in 0..count {
        let a = (index % 2) as u8;
        let mut body = vec![0, 0x20, a];
        for i in 0..24 {
            body.extend([0x20, 1 - a, 0x6a, 0x41, i, 0x73, 0x41, 3, 0x77]);
            if i == 10 {
                body.extend([0x22, a]);
            }
        }
        body.push(0x0b);
        leb(body.len(), &mut code);
        code.extend(body);
    }
    append(&mut bytes, 10, &code);
    append(&mut bytes, 0, b"\x04noteCAD");
    bytes
}

#[test]
fn leaves_only_read_locals_and_do_not_call_other_functions() {
    let original = input(130);
    let result = compact(&original, 0).unwrap();
    assert!(result.len() < original.len() / 2);
    assert!(result.ends_with(b"\x04noteCAD"));
    assert_eq!(result, compact(&original, 0).unwrap());
    let before = parse::parse(&original).unwrap();
    let after = parse::parse(&result).unwrap();
    assert!(after.bodies.len() > before.bodies.len());
    let mut index = 0;
    for p in wasmparser::Parser::new(0).parse_all(&result) {
        if let wasmparser::Payload::CodeSectionEntry(body) = p.unwrap() {
            let mut writes = 0;
            for op in body.get_operators_reader().unwrap() {
                match op.unwrap() {
                    wasmparser::Operator::Call { function_index } => {
                        assert!(index < 130 && function_index >= 130);
                    }
                    wasmparser::Operator::LocalTee { .. } => writes += 1,
                    _ => {}
                }
            }
            assert_eq!(writes, usize::from(index < 130));
            index += 1;
        }
    }
}

#[test]
fn skip_at_the_limit_or_when_the_input_cannot_shrink() {
    let original = input(20);
    assert_eq!(compact(&original, original.len()).unwrap(), original);
    let empty = b"\0asm\x01\0\0\0";
    assert_eq!(compact(empty, 0).unwrap(), empty);
}

#[test]
fn reject_malformed_code_and_function_imports() {
    let mut bytes = input(2);
    bytes.truncate(bytes.len() - 14);
    assert!(compact(&bytes, 0).is_err());
    let mut imported = b"\0asm\x01\0\0\0".to_vec();
    append(&mut imported, 1, &[1, 0x60, 0, 0]);
    append(&mut imported, 2, &[1, 1, b'm', 1, b'f', 0, 0]);
    Validator::new().validate_all(&imported).unwrap();
    assert!(compact(&imported, 0).is_err());
}
