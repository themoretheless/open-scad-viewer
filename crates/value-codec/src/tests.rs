use super::*;
#[test]
fn documents_and_binary_roundtrip() {
    let text =
        r#"{"unicode":"\ud83d\ude00","items":[null,true,false,1,-2,1.25],"object":{"x":2}}"#;
    let value: Value = from_str(text).unwrap();
    assert_eq!(value["unicode"], "😀");
    assert_eq!(from_str::<Value>(&value.to_string()).unwrap(), value);
    let bytes = encode_binary(&value).unwrap();
    assert_eq!(decode_binary(&bytes).unwrap(), value);
    for n in 0..bytes.len() {
        assert!(decode_binary(&bytes[..n]).is_err())
    }
}
#[test]
fn reject_invalid_documents() {
    for text in [
        "[1,]",
        "{\"a\":1,}",
        "01",
        "1.",
        "1e",
        "NaN",
        "\"\\ud800\"",
        "\"\\udfff\"",
        "\"\n\"",
        "null true",
    ] {
        assert!(from_str::<Value>(text).is_err(), "{text}")
    }
    assert!(from_str::<Value>(&format!("{}0{}", "[".repeat(130), "]".repeat(130))).is_err())
}
#[test]
fn bounded_binary_reader() {
    for b in [
        b"MGV1\x05\xff\xff\xff\xff".as_slice(),
        b"MGV1\xff",
        b"MGV1\0\0",
    ] {
        assert!(decode_binary(b).is_err())
    }
    let v = json!({"n":u64::MAX,"negative":i64::MIN,"zero":-0.0});
    let out = decode_binary(&encode_binary(&v).unwrap()).unwrap();
    assert_eq!(out["n"].as_u64(), Some(u64::MAX));
    assert!(out["zero"].as_f64().unwrap().is_sign_negative())
}
#[test]
fn compact_numeric_arrays_keep_the_value_shape() {
    // Dense float and u32 arrays pack without per-element tags; the decoded
    // Value must be identical (Float stays Float, Unsigned stays Unsigned).
    let floats: Vec<f64> = (0..64).map(|i| i as f64 * -0.125 + 3.5).collect();
    let ids: Vec<u64> = (0..40).map(|i| i * 7919).collect();
    let value = json!({"floats": floats, "ids": ids, "small": [1.5, 2.5]});
    let bytes = encode_binary(&value).unwrap();
    assert_eq!(decode_binary(&bytes).unwrap(), value);
    // Payload: 64 floats at 8 bytes, 40 ids at 4 bytes, plus small arrays.
    let legacy: usize = 4 + 1 + 2 * (1 + 4) + (1 + 4 + 64 * 9) + (1 + 4 + 40 * 9) + (1 + 4 + 2 * 9);
    assert!(bytes.len() < legacy, "{} !< {}", bytes.len(), legacy);
    // A non-finite float keeps the general element encoding and stays refused.
    let bad = Value::Array(
        [1.0, f64::NAN, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]
            .into_iter()
            .map(|n| Value::Number(Number::Float(n)))
            .collect(),
    );
    let bytes = encode_binary(&bad).unwrap();
    assert!(decode_binary(&bytes).is_err());
}
