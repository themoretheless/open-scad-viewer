//! A strict reader for the few GLB and PNG features the writer uses. It shares
//! no code with the writer, checksums are computed bit by bit.

pub struct Model {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub translation: [f64; 3],
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

#[derive(Debug)]
enum Json {
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}
impl Json {
    fn get(&self, key: &str) -> &Json {
        match self {
            Json::Object(o) => &o.iter().find(|e| e.0 == key).expect(key).1,
            other => panic!("{key} in {other:?}"),
        }
    }
    fn at(&self, i: usize) -> &Json {
        &self.list()[i]
    }
    fn list(&self) -> &[Json] {
        match self {
            Json::List(l) => l,
            other => panic!("list expected: {other:?}"),
        }
    }
    fn number(&self) -> f64 {
        match self {
            Json::Number(n) => *n,
            other => panic!("number expected: {other:?}"),
        }
    }
    fn size(&self, key: &str) -> usize {
        self.get(key).number() as usize
    }
    fn text(&self) -> &str {
        match self {
            Json::Text(t) => t,
            other => panic!("text expected: {other:?}"),
        }
    }
}

struct Parser<'a>(&'a [u8]);
impl Parser<'_> {
    fn eat(&mut self, c: u8) {
        assert_eq!(self.0[0], c);
        self.0 = &self.0[1..];
    }
    fn items(&mut self, open: u8, close: u8, mut item: impl FnMut(&mut Self)) {
        self.eat(open);
        while self.0[0] != close {
            item(self);
            if self.0[0] == b',' {
                self.eat(b',');
                assert_ne!(self.0[0], close);
            }
        }
        self.eat(close);
    }
    fn string(&mut self) -> String {
        self.eat(b'"');
        let end = self.0.iter().position(|&c| c == b'"').unwrap();
        let text = std::str::from_utf8(&self.0[..end]).unwrap().to_string();
        assert!(!text.contains('\\'));
        self.0 = &self.0[end + 1..];
        text
    }
    fn value(&mut self) -> Json {
        while self.0[0] == b' ' {
            self.eat(b' ');
        }
        let value = match self.0[0] {
            b'{' => {
                let mut o = Vec::new();
                self.items(b'{', b'}', |p| {
                    while p.0[0] == b' ' {
                        p.eat(b' ');
                    }
                    let key = p.string();
                    p.eat(b':');
                    o.push((key, p.value()));
                });
                Json::Object(o)
            }
            b'[' => {
                let mut l = Vec::new();
                self.items(b'[', b']', |p| l.push(p.value()));
                Json::List(l)
            }
            b'"' => Json::Text(self.string()),
            _ => {
                let end = self
                    .0
                    .iter()
                    .position(|c| !b"+-.0123456789eE".contains(c))
                    .unwrap_or(self.0.len());
                let n = std::str::from_utf8(&self.0[..end]).unwrap();
                self.0 = &self.0[end..];
                Json::Number(n.parse().unwrap())
            }
        };
        while self.0.first() == Some(&b' ') {
            self.eat(b' ');
        }
        value
    }
}

fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn u32_be(b: &[u8]) -> usize {
    u32::from_be_bytes(b[..4].try_into().unwrap()) as usize
}

pub fn read(glb: &[u8]) -> Model {
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(u32_le(&glb[4..]), 2);
    assert_eq!(u32_le(&glb[8..]) as usize, glb.len());
    let json_length = u32_le(&glb[12..]) as usize;
    assert_eq!(json_length % 4, 0);
    assert_eq!(&glb[16..20], b"JSON");
    let mut parser = Parser(&glb[20..20 + json_length]);
    let json = parser.value();
    assert!(parser.0.is_empty());
    let rest = &glb[20 + json_length..];
    let length = u32_le(rest) as usize;
    assert_eq!(length % 4, 0);
    assert_eq!(&rest[4..8], b"BIN\0");
    let binary = &rest[8..];
    assert_eq!(binary.len(), length);
    assert_eq!(json.get("buffers").at(0).size("byteLength"), length);
    assert_eq!(json.get("asset").get("version").text(), "2.0");

    let view = |i: usize| {
        let v = json.get("bufferViews").at(i);
        let (from, length) = (v.size("byteOffset"), v.size("byteLength"));
        &binary[from..from + length]
    };
    let accessor = |i: usize, component: usize, kind: &str, width: usize| {
        let a = json.get("accessors").at(i);
        assert_eq!(a.size("componentType"), component);
        assert_eq!(a.get("type").text(), kind);
        let data = view(a.size("bufferView"));
        assert_eq!(data.len(), a.size("count") * width);
        data
    };
    let primitive = json.get("meshes").at(0).get("primitives").at(0);
    let attributes = primitive.get("attributes");
    let floats = |data: &[u8]| -> Vec<f32> {
        data.chunks(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect()
    };
    let positions: Vec<[f32; 3]> = floats(accessor(attributes.size("POSITION"), 5126, "VEC3", 12))
        .chunks(3)
        .map(|c| c.try_into().unwrap())
        .collect();
    let bounds = json.get("accessors").at(attributes.size("POSITION"));
    for k in 0..3 {
        let low = positions.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min);
        let high = positions
            .iter()
            .map(|p| p[k])
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(bounds.get("min").at(k).number() as f32, low);
        assert_eq!(bounds.get("max").at(k).number() as f32, high);
    }
    let uvs: Vec<[f32; 2]> = floats(accessor(attributes.size("TEXCOORD_0"), 5126, "VEC2", 8))
        .chunks(2)
        .map(|c| c.try_into().unwrap())
        .collect();
    assert_eq!(uvs.len(), positions.len());
    let triangles: Vec<[u32; 3]> = accessor(primitive.size("indices"), 5125, "SCALAR", 4)
        .chunks(12)
        .map(|b| [u32_le(b), u32_le(&b[4..]), u32_le(&b[8..])])
        .collect();
    assert!(
        triangles
            .iter()
            .flatten()
            .all(|&i| (i as usize) < positions.len())
    );
    let material = json.get("materials").at(primitive.size("material"));
    let texture = material
        .get("pbrMetallicRoughness")
        .get("baseColorTexture")
        .size("index");
    let image = json.get("textures").at(texture).size("source");
    let image = json.get("images").at(image);
    assert_eq!(image.get("mimeType").text(), "image/png");
    let (width, height, rgb) = read_png(view(image.size("bufferView")));
    let translation = json.get("nodes").at(0).get("translation");
    Model {
        positions,
        uvs,
        triangles,
        translation: std::array::from_fn(|k| translation.at(k).number()),
        width,
        height,
        rgb,
    }
}

pub fn read_png(png: &[u8]) -> (usize, usize, Vec<u8>) {
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut rest = &png[8..];
    let (mut header, mut stream, mut ended) = (Vec::new(), Vec::new(), false);
    while !rest.is_empty() {
        assert!(!ended);
        let length = u32_be(rest);
        let body = &rest[4..8 + length];
        let mut crc = u32::MAX;
        for &byte in body {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 == 1 { 0xedb88320 } else { 0 };
            }
        }
        assert_eq!(!crc as usize, u32_be(&rest[8 + length..]), "chunk CRC");
        match &body[..4] {
            b"IHDR" => header = body[4..].to_vec(),
            b"IDAT" => stream.extend_from_slice(&body[4..]),
            b"IEND" => ended = true,
            other => panic!("{other:?}"),
        }
        rest = &rest[12 + length..];
    }
    assert!(ended);
    let (width, height) = (u32_be(&header), u32_be(&header[4..]));
    assert_eq!(header[8..], [8, 2, 0, 0, 0]);
    assert_eq!((stream[0] as usize * 256 + stream[1] as usize) % 31, 0);
    assert_eq!(stream[0] & 15, 8);
    let (mut raw, mut at) = (Vec::new(), 2);
    loop {
        let last = stream[at];
        assert!(last < 2);
        let length = u16::from_le_bytes([stream[at + 1], stream[at + 2]]);
        let check = u16::from_le_bytes([stream[at + 3], stream[at + 4]]);
        assert_eq!(length, !check);
        raw.extend_from_slice(&stream[at + 5..at + 5 + length as usize]);
        at += 5 + length as usize;
        if last == 1 {
            break;
        }
    }
    let (mut a, mut b) = (1usize, 0usize);
    for &byte in &raw {
        a = (a + byte as usize) % 65521;
        b = (b + a) % 65521;
    }
    assert_eq!(u32_be(&stream[at..]), b * 65536 + a, "Adler");
    assert_eq!(stream.len(), at + 4);
    assert_eq!(raw.len(), (width * 3 + 1) * height);
    let rgb = raw
        .chunks(width * 3 + 1)
        .flat_map(|row| {
            assert_eq!(row[0], 0);
            row[1..].to_vec()
        })
        .collect();
    (width, height, rgb)
}
