//! Byte writers: an uncompressed PNG and a binary glTF 2.0 file that holds it.
use super::TextureAtlas;
use crate::{Result, dense::Surface, math::point_bounds};

fn crc32(table: &[u32; 256], parts: &[&[u8]]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in parts.iter().copied().flatten() {
        crc = table[((crc ^ byte as u32) & 255) as usize] ^ (crc >> 8);
    }
    !crc
}

fn crc_table() -> [u32; 256] {
    std::array::from_fn(|i| {
        (0..8).fold(i as u32, |c, _| {
            if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            }
        })
    })
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 bytes are the most that cannot overflow before the remainder.
    for part in data.chunks(5552) {
        for &byte in part {
            a += byte as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// 8-bit RGB PNG with stored, uncompressed data: larger than needed, but
/// without a compressor and the same bytes everywhere.
pub fn encode_png(width: usize, height: usize, rgb: &[u8]) -> Result<Vec<u8>> {
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || rgb.len() != width * height * 3
    {
        return Err(crate::error(
            "PNG needs RGB pixels with sides from 1 to 16384",
        ));
    }
    let table = crc_table();
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in rgb.chunks_exact(width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let blocks = raw.len().div_ceil(65535);
    let mut stream = Vec::with_capacity(raw.len() + blocks * 5 + 6);
    stream.extend([0x78, 0x01]);
    for (i, block) in raw.chunks(65535).enumerate() {
        let length = block.len() as u16;
        stream.push(u8::from(i + 1 == blocks));
        stream.extend(length.to_le_bytes());
        stream.extend((!length).to_le_bytes());
        stream.extend_from_slice(block);
    }
    stream.extend(adler32(&raw).to_be_bytes());
    drop(raw);
    let mut header = Vec::with_capacity(13);
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut png = Vec::with_capacity(stream.len() + 64);
    png.extend(b"\x89PNG\r\n\x1a\n");
    for (name, data) in [
        (b"IHDR", header.as_slice()),
        (b"IDAT", &stream),
        (b"IEND", &[]),
    ] {
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(name);
        png.extend_from_slice(data);
        png.extend(crc32(&table, &[name, data]).to_be_bytes());
    }
    Ok(png)
}

fn pad(bytes: &mut Vec<u8>, with: u8) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(with);
    }
}

/// GLB with one textured, unlit mesh. Axes and units are those of the surface;
/// the node carries the offset of its centre, so single precision is enough
/// for scenes far from the origin.
pub fn write_textured_glb(surface: &Surface, atlas: &TextureAtlas) -> Result<Vec<u8>> {
    if surface
        .triangles
        .iter()
        .flatten()
        .any(|&i| i as usize >= surface.positions.len())
        || surface.triangles.is_empty()
        || surface.positions.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(crate::error("Invalid surface for GLB"));
    }
    let split = atlas.split_vertices(surface)?;
    let png = encode_png(atlas.width, atlas.height, &atlas.rgb)?;
    let bounds = point_bounds(&surface.positions)?;
    let center: [f64; 3] = std::array::from_fn(|k| (bounds.min[k] + bounds.max[k]) / 2.);
    let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    let count = split.source.len();
    let positions = count * 12;
    let uvs = count * 8;
    let indices = split.triangles.len() * 12;
    let mut binary = Vec::with_capacity(positions + uvs + indices + png.len() + 4);
    for &i in &split.source {
        for k in 0..3 {
            let value = (surface.positions[i as usize][k] - center[k]) as f32;
            if !value.is_finite() {
                return Err(crate::error("The surface is too large for GLB coordinates"));
            }
            low[k] = low[k].min(value);
            high[k] = high[k].max(value);
            binary.extend(value.to_le_bytes());
        }
    }
    for uv in split.uvs.iter().flatten() {
        binary.extend(uv.to_le_bytes());
    }
    for i in split.triangles.iter().flatten() {
        binary.extend(i.to_le_bytes());
    }
    let image = binary.len();
    binary.extend_from_slice(&png);
    pad(&mut binary, 0);
    let json = format!(
        concat!(
            r#"{{"asset":{{"version":"2.0","generator":"photogrammetry-core"}},"#,
            r#""extensionsUsed":["KHR_materials_unlit"],"scene":0,"scenes":[{{"nodes":[0]}}],"#,
            r#""nodes":[{{"mesh":0,"translation":{center:?}}}],"#,
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"indices":2,"material":0}}]}}],"#,
            r#""materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}},"metallicFactor":0,"roughnessFactor":1}},"extensions":{{"KHR_materials_unlit":{{}}}}}}],"#,
            r#""textures":[{{"source":0,"sampler":0}}],"#,
            r#""samplers":[{{"magFilter":9729,"minFilter":9729,"wrapS":33071,"wrapT":33071}}],"#,
            r#""images":[{{"bufferView":3,"mimeType":"image/png"}}],"#,
            r#""accessors":[{{"bufferView":0,"componentType":5126,"count":{count},"type":"VEC3","min":{low:?},"max":{high:?}}},"#,
            r#"{{"bufferView":1,"componentType":5126,"count":{count},"type":"VEC2"}},"#,
            r#"{{"bufferView":2,"componentType":5125,"count":{index_count},"type":"SCALAR"}}],"#,
            r#""bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{positions},"target":34962}},"#,
            r#"{{"buffer":0,"byteOffset":{positions},"byteLength":{uvs},"target":34962}},"#,
            r#"{{"buffer":0,"byteOffset":{index_start},"byteLength":{indices},"target":34963}},"#,
            r#"{{"buffer":0,"byteOffset":{image},"byteLength":{png_length}}}],"#,
            r#""buffers":[{{"byteLength":{length}}}]}}"#,
        ),
        center = center,
        count = count,
        low = low,
        high = high,
        index_count = split.triangles.len() * 3,
        positions = positions,
        uvs = uvs,
        index_start = positions + uvs,
        indices = indices,
        image = image,
        png_length = png.len(),
        length = binary.len(),
    );
    let mut json = json.into_bytes();
    pad(&mut json, b' ');
    let total = 12 + 8 + json.len() + 8 + binary.len();
    let Ok(total) = u32::try_from(total) else {
        return Err(crate::error("The GLB exceeds the limit of 4 GiB"));
    };
    let mut glb = Vec::with_capacity(total as usize);
    glb.extend(b"glTF");
    glb.extend(2u32.to_le_bytes());
    glb.extend(total.to_le_bytes());
    glb.extend((json.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend((binary.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend_from_slice(&binary);
    Ok(glb)
}
