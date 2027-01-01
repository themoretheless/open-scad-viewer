//! From photos of a painted half ball on a table, taken through a bent lens, to a closed body
//! with the photos on it.
use super::solid_scene::*;
use super::*;
use photogrammetry_core::dense::closed::check_closed;
use photogrammetry_core::metrology::{Similarity, fit_points};
use photogrammetry_core::texture::{AtlasOptions, TextureAtlas, bake_atlas};

fn decoded(bytes: Result<Vec<u8>>) -> Value {
    value_codec::decode_binary(&bytes.unwrap()).unwrap()["value"].clone()
}
fn surface(value: &Value) -> Surface {
    Surface {
        positions: field(value, "positions").unwrap(),
        colors: field(value, "colors").unwrap(),
        triangles: field(value, "triangles").unwrap(),
    }
}
fn with_session<T>(act: impl FnOnce(&mut Session) -> T) -> T {
    PHOTO.with(|session| act(&mut session.borrow_mut()))
}

/// Mean difference between the atlas in the middle of every triangle a photo shows and
/// the paint at that place of the scene, in levels of 255.
fn paint_error(scene: &Surface, atlas: &TextureAtlas, pose: &Similarity) -> f64 {
    let (mut sum, mut count) = (0., 0.);
    for (t, corners) in scene.triangles.iter().enumerate() {
        if atlas.views[t].is_none() {
            continue;
        }
        let mean = |v: [f64; 3]| (v[0] + v[1] + v[2]) / 3.;
        let p = corners.map(|i| pose.apply(scene.positions[i as usize]));
        let p: V3 = std::array::from_fn(|k| mean([p[0][k], p[1][k], p[2][k]]));
        let uv = atlas.uvs[t];
        let uv = std::array::from_fn(|k| mean([uv[0][k], uv[1][k], uv[2][k]].map(f64::from)));
        let (seen, true_color) = (atlas.sample(uv), paint(on_scene(p)));
        sum += mean(std::array::from_fn(|k| {
            (f64::from(seen[k]) - true_color[k]).abs()
        }));
        count += 1.;
    }
    assert!(count > 1000., "{count}");
    sum / count
}

#[test]
fn bent_photos_become_a_closed_body_with_the_photos_in_place() {
    decoded(dispatch_bytes(json!({"action": "clear"})));
    assert!(solid_host(64, 0).unwrap_err().message.contains("first"));
    assert!(atlas_host(256).unwrap_err().message.contains("first"));
    let (truth, photos) = photos();
    for photo in &photos {
        // The guess of a user who knows neither the focal length nor the lens.
        let focal = photo.focal * 1.04;
        add(SIDE, SIDE, focal, photo.rgb.clone().into_boxed_slice()).unwrap();
    }
    let report = decoded(dispatch_bytes(json!({"action": "sparse"})))["diagnostics"].clone();
    let group = &report["selfCalibration"]["groups"][0];
    println!("{group:?}");
    assert_eq!(group["applied"], json!(true));
    let lens = Calibration {
        fx: field(group, "focal").unwrap(),
        fy: field(group, "focal").unwrap(),
        k1: field(group, "k1").unwrap(),
        k2: field(group, "k2").unwrap(),
        ..LENS
    };
    assert!((lens.fx / LENS.fx - 1.).abs() < 0.02);

    decoded(dispatch_bytes(
        json!({"action": "dense", "resolution": 128}),
    ));
    assert!(solid_compact_host(3000).is_err());
    let clock = std::time::Instant::now();
    let answer = decoded(solid_host(96, 1));
    println!("closed in {:?}: {:?}", clock.elapsed(), answer["report"]);
    let body = surface(&answer);
    check_closed(&body).unwrap();
    let filled: Vec<u32> = field(&answer, "filled").unwrap();
    assert_eq!(filled.len(), body.positions.len().div_ceil(32));
    let share = filled.iter().map(|w| w.count_ones()).sum::<u32>() as f64;
    let share = share / body.positions.len() as f64;
    assert!((0.01..0.6).contains(&share), "{share}");
    assert!(answer["report"]["base"]["normal"].as_array().is_some());

    // Camera places give the true size and pose.
    let pose = with_session(|s| {
        let found = s.sparse.as_ref().unwrap().cameras.iter();
        let (found, known): (Vec<V3>, Vec<V3>) = found
            .zip(&truth)
            .filter_map(|(a, b)| a.as_ref().map(|a| (a.center(), b.center())))
            .unzip();
        assert!(found.len() > 12);
        fit_points(&found, &known, true).unwrap().transform
    });
    let volume: f64 = field(&answer["report"], "volume").unwrap();
    let ratio = volume * pose.scale.powi(3) / VOLUME;
    println!("volume ratio {ratio}, {} triangles", body.triangles.len());
    assert!((0.93..1.07).contains(&ratio), "{ratio}");

    let small = surface(&decoded(solid_compact_host(3000)));
    assert!(small.triangles.len() <= 3000);
    let kept = check_closed(&small).unwrap() / volume;
    assert!((kept - 1.).abs() < 0.02, "{kept}");

    // The photos in the session are straight, and no lens belongs to them: the texture
    // is as true as with the photos as taken and their lens, and far from what the
    // photos as taken give without it. The table reaches the corners of the photos,
    // where the lens matters.
    let (stored, straight, bent) = with_session(|s| {
        let (sparse, scene) = (s.sparse.as_ref().unwrap(), s.dense.as_ref().unwrap());
        let stored = s.bake(scene, 2048).unwrap();
        let other = |lenses: Vec<Option<Calibration>>| {
            let options = AtlasOptions {
                max_side: 2048,
                lenses,
                ..Default::default()
            };
            bake_atlas(scene, &photos, sparse, &options, |_, _, _| true).unwrap()
        };
        let with_lens = other(vec![Some(lens.clone()); photos.len()]);
        [stored, with_lens, other(Vec::new())]
            .map(|atlas| paint_error(scene, &atlas, &pose))
            .into()
    });
    println!("paint error: stored {stored}, lens {straight}, neither {bent}");
    assert!(stored < 1.3 * straight && stored * 1.5 < bent);

    let answer = atlas_host(1024).unwrap();
    assert_eq!(answer["source"], json!("solid"));
    assert!(answer["report"]["unseenAreaShare"].as_f64().unwrap() < 0.4);
    let (ptr, len) = (answer["ptr"].as_f64(), answer["len"].as_f64());
    let glb = unsafe { crate::take(ptr.unwrap() as usize, len.unwrap() as usize) };
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(&glb[8..12], (glb.len() as u32).to_le_bytes());

    // A failed closing leaves the surface, which then takes the photos itself.
    assert!(solid_host(7, 0).is_err());
    assert!(solid_compact_host(3000).is_err());
    let answer = atlas_host(2048).unwrap();
    assert_eq!(answer["source"], json!("dense"));
    unsafe {
        crate::photo_free(
            answer["ptr"].as_f64().unwrap() as usize,
            answer["len"].as_f64().unwrap() as usize,
        )
    };
    // A new photo makes all of it outdated.
    add(SIDE, SIDE, 200., photos[0].rgb.clone().into_boxed_slice()).unwrap();
    assert!(with_session(|s| s.views.is_empty()
        && s.solid.is_none()
        && s.dense.is_none()));
    decoded(dispatch_bytes(json!({"action": "clear"})));
}
