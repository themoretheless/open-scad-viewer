//! Golden models for interchange tests (ADR 0011). Kernel tests build a model and compare it
//! with a committed JSON file; `cad-step` tests read the same file and check the STEP round
//! trip. Numbers compare with a relative tolerance of 1e-9 so that libm differences between
//! hosts do not fail the comparison. Set `BREP_UPDATE_EXCHANGE_FIXTURES=1` to rewrite files.
use std::collections::BTreeMap;
use value_codec::Value;

pub(crate) const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/exchange");

pub(crate) fn assert_matches(name: &str, actual: Value) {
    let path = format!("{DIR}/{name}.json");
    if std::env::var_os("BREP_UPDATE_EXCHANGE_FIXTURES").is_some() {
        std::fs::create_dir_all(DIR).unwrap();
        std::fs::write(&path, value_codec::to_string(&actual).unwrap()).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}; run with BREP_UPDATE_EXCHANGE_FIXTURES=1 to create it"));
    let expected: Value = value_codec::from_str(&text).unwrap();
    assert_ids_equivalent(
        &expected,
        &actual,
        name,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
    );
}

/// Numeric interchange comparison deliberately admits host-libm rounding. A
/// derived topology hash therefore cannot be compared as an authored string:
/// compare its reference graph instead, including uniqueness in both models.
fn assert_ids_equivalent<'a, 'b>(
    expected: &'a Value,
    actual: &'b Value,
    at: &str,
    expected_ids: &mut BTreeMap<&'a str, usize>,
    actual_ids: &mut BTreeMap<&'b str, usize>,
) {
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= 1e-9 * a.abs().max(1.), "{at}: fixture {a}, actual {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: array length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert_ids_equivalent(x, y, &format!("{at}[{i}]"), expected_ids, actual_ids);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{at}: keys");
            for (k, x) in a {
                assert_ids_equivalent(x, &b[k], &format!("{at}.{k}"), expected_ids, actual_ids);
            }
        }
        (Value::String(a), Value::String(b)) if is_topology_id(a) || is_topology_id(b) => {
            assert!(is_topology_id(a) && is_topology_id(b), "{at}: topology ID kind");
            let next_expected = expected_ids.len() + 1;
            let expected_id = *expected_ids.entry(a).or_insert(next_expected);
            let next_actual = actual_ids.len() + 1;
            let actual_id = *actual_ids.entry(b).or_insert(next_actual);
            assert_eq!(expected_id, actual_id, "{at}: topology ID reference graph");
        }
        _ => assert_eq!(expected, actual, "{at}"),
    }
}

fn is_topology_id(value: &str) -> bool {
    let Some((kind, hash)) = value.split_once(':') else {
        return false;
    };
    matches!(kind, "v" | "e" | "l" | "f" | "s" | "b")
        && matches!(hash.len(), 16 | 32)
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_rounded_ids_compare_by_reference_graph() {
        let expected: Value = value_codec::from_str(
            r#"{"ids":["b:58ea5c6894d81f2649f56204d8004d3a","b:58ea5c6894d81f2649f56204d8004d3a"],"coordinate":1.0}"#,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let actual: Value = value_codec::from_str(
            r#"{"ids":["b:0f29f3e70f990525e4cff42f536c23d6","b:0f29f3e70f990525e4cff42f536c23d6"],"coordinate":1.0000000001}"#,
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert_ids_equivalent(
            &expected,
            &actual,
            "fixture",
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
        );
    }
}
