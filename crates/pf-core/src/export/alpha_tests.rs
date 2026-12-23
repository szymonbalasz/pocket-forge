//! Exports that keep transparency (FR-EXP-36..39, #78): the goldens through `export_start`, and
//! the exports that must be the same bytes as an opaque project's.

use image::{ColorType, DynamicImage, Rgba, RgbaImage};

use super::*;

const SIZE: u32 = 256;

/// A generated token: a round shield with a ring and a soft rim. The colour under alpha 0 is a
/// loud green, so any use of it shows.
fn token() -> RgbaImage {
    let c = f64::from(SIZE) / 2.0;
    RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let (dx, dy) = (f64::from(x) + 0.5 - c, f64::from(y) + 0.5 - c);
        let d = dx.hypot(dy);
        let a = ((101.0 - d) / 2.0).clamp(0.0, 1.0);
        let [r, g, b] = if a == 0.0 {
            [0, 255, 0]
        } else if d > 86.0 {
            [92, 70, 44]
        } else if (dx.abs() < 9.0) || (dy.abs() < 9.0) {
            [214, 178, 74]
        } else {
            [(60 + x / 4) as u8, (30 + y / 8) as u8, 48]
        };
        Rgba([r, g, b, (a * 255.0).round() as u8])
    })
}

fn bytes_of(img: impl Into<DynamicImage>, format: image::ImageFormat) -> Vec<u8> {
    let mut out = Vec::new();
    img.into()
        .write_to(&mut io::Cursor::new(&mut out), format)
        .unwrap();
    out
}

fn png(img: impl Into<DynamicImage>) -> Vec<u8> {
    bytes_of(img, image::ImageFormat::Png)
}

/// The token as every RGB8 use shows it.
fn over_grey(img: &RgbaImage) -> RgbImage {
    pf_imaging::to_rgb8_flattened(img.clone().into())
}

fn setup_token() -> T {
    setup_file("tokens", "Shield.png", &png(token()), |_| {})
}

/// What the provider gives back for a region of the token (it saw it over mid grey), baked: an
/// axe blade from `x0` to `x1`, grey with a little noise where the token was transparent, and a
/// feathered edge.
fn axe_patch(x0: u32, x1: u32) -> (RgbaImage, i64, i64) {
    let flat = over_grey(&token());
    let (left, top, w, h) = (x0 - 12, 92, x1 - x0 + 24, 72);
    let img = RgbaImage::from_fn(w, h, |px, py| {
        let (x, y) = (left + px, top + py);
        let blade = (x0..x1).contains(&x) && (108..148).contains(&y);
        let rgb = if blade {
            [150 + (y - 108) as u8, 170, 215]
        } else {
            let noise = ((x * 7 + y * 13) % 7) as i16 - 3;
            flat.get_pixel(x, y)
                .0
                .map(|v| (i16::from(v) + noise).clamp(0, 255) as u8)
        };
        let edge = px.min(py).min(w - 1 - px).min(h - 1 - py);
        Rgba([rgb[0], rgb[1], rgb[2], (edge * 40).min(255) as u8])
    });
    (img, i64::from(left), i64::from(top))
}

impl T {
    fn file(&self, rel: &str) -> Vec<u8> {
        std::fs::read(self.project.join(rel)).unwrap()
    }

    /// An export as RGBA, after checking that the file has an alpha channel.
    fn rgba(&self, rel: &str) -> RgbaImage {
        let img = image::open(self.project.join(rel)).unwrap();
        assert_eq!(img.color(), ColorType::Rgba8, "{rel}");
        img.to_rgba8()
    }

    fn export(&self, s: Value) -> Value {
        self.start(s, true).unwrap();
        self.last_event("export:done")
    }

    fn plan(&self, s: Value) -> Value {
        self.core
            .dispatch("export_plan", json!({"settings": s}))
            .unwrap()
    }

    fn warns(&self, s: Value) -> bool {
        self.plan(s)["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["code"] == "edit_outside")
    }
}

fn keep(mut s: Value, on: bool) -> Value {
    s["keep_alpha"] = json!(on);
    s
}

/// An RGBA golden. The goldens are made on macOS, so ±1 everywhere (OQ-IMG-07), with colour as it
/// shows: a faint pixel's own colour can't be more exact than its alpha.
fn assert_golden_rgba(name: &str, got: &RgbaImage) {
    let path = fixtures()
        .join("goldens/export")
        .join(format!("{name}.png"));
    if std::env::var("PF_UPDATE_GOLDENS").as_deref() == Ok("1") {
        got.save(&path).unwrap();
        return;
    }
    let want = image::open(&path)
        .unwrap_or_else(|e| {
            panic!(
                "golden {}: {e} (PF_UPDATE_GOLDENS=1 writes it)",
                path.display()
            )
        })
        .to_rgba8();
    assert_eq!(got.dimensions(), want.dimensions(), "{name}");
    for ((x, y, g), w) in got.enumerate_pixels().zip(want.pixels()) {
        let shown = |p: &Rgba<u8>, i: usize| i32::from(p.0[i]) * i32::from(p.0[3]);
        let close = g.0[3].abs_diff(w.0[3]) <= 1
            && (0..3).all(|i| (shown(g, i) - shown(w, i)).abs() <= 2 * 255);
        assert!(close, "{name}: {:?} for {:?} at {x},{y}", g.0, w.0);
    }
}

// ------------------------------------------------------------------ FR-EXP-36

#[test]
fn fr_exp_36_a_transparent_token_exports_its_own_pixels() {
    let t = setup_token();
    t.export(settings(None, None, "png"));
    assert!(t.rgba("exports/Shield.png") == token(), "every byte");
    assert_eq!(t.manifest_export()["last"]["alpha"], true);

    t.export(settings(None, None, "webp"));
    let webp = t.rgba("exports/Shield.webp");
    for (got, want) in webp.pixels().zip(token().pixels()) {
        assert_eq!(got.0[3], want.0[3], "lossy WebP keeps the alpha exactly");
    }

    // A WebP base is read whole, not in strips; the pixels are its own as well.
    let webp_base = bytes_of(token(), image::ImageFormat::WebP);
    let t = setup_file("tokens", "Shield.webp", &webp_base, |_| {});
    t.export(settings(None, None, "png"));
    assert!(t.rgba("exports/Shield.png") == token());
}

#[test]
fn fr_exp_36_golden_e_a_half_size_token_has_no_fringe() {
    let t = setup_token();
    let done = t.export(settings(Some(64.0), Some(32), "png"));
    assert_eq!(
        (&done["width"], &done["height"]),
        (&json!(128), &json!(128))
    );
    let out = t.rgba("exports/Shield_32px.png");
    assert_golden_rgba("e-alpha-half", &out);
    // The rim is one flat brown: its soft edge is that brown, not greyer, darker or greener.
    let mut soft = 0;
    for p in out.pixels().filter(|p| (32..224).contains(&p.0[3])) {
        soft += 1;
        for (got, want) in p.0.iter().zip([92, 70, 44]) {
            assert!(got.abs_diff(want) <= 10, "{:?}", p.0);
        }
    }
    assert!(soft > 100, "{soft} soft pixels");
}

/// JPEG, and any format with the setting off, are the bytes an opaque project over `#808080`
/// gives: the path, and so the result, of today.
#[test]
fn fr_exp_36_37_jpeg_and_the_setting_off_are_todays_bytes() {
    let t = setup_token();
    let flat = setup_file("tokens", "Shield.png", &png(over_grey(&token())), |_| {});
    let (patch, x, y) = axe_patch(190, 244);
    t.add_layer(&patch, x, y);
    flat.add_layer(&patch, x, y);
    for (px, target, stem) in [
        (None, None, "Shield"),
        (Some(64.0), Some(32), "Shield_32px"),
    ] {
        for (format, ext, on) in [
            ("jpeg", "jpg", true),
            ("jpeg", "jpg", false),
            ("png", "png", false),
            ("webp", "webp", false),
        ] {
            let s = settings(px, target, format);
            t.export(keep(s.clone(), on));
            flat.export(s);
            let rel = format!("exports/{stem}.{ext}");
            assert!(t.file(&rel) == flat.file(&rel), "{rel}, keep_alpha {on}");
            assert!(t.manifest_export()["last"].get("alpha").is_none(), "{rel}");
        }
    }
}

/// An opaque map saved with an alpha channel gives the bytes of the same map without one, and
/// its file isn't read a second time.
#[test]
fn fr_exp_36_39_an_opaque_map_is_todays_bytes_with_no_second_read() {
    let map = map_image(96, 64);
    let rgba = setup_file(
        "maps",
        "Crypt.png",
        &png(DynamicImage::ImageRgb8(map.clone()).into_rgba8()),
        |_| {},
    );
    let rgb = setup_with(&map, Faults::none());
    let base = rgba.core.state().project.as_ref().unwrap().base_path();
    std::fs::remove_file(base.unwrap()).unwrap();
    for (s, rel) in [
        (settings(None, None, "png"), "exports/Crypt.png"),
        (settings(None, None, "webp"), "exports/Crypt.webp"),
        (
            settings(Some(16.0), Some(8), "png"),
            "exports/Crypt_8px.png",
        ),
    ] {
        assert_eq!(rgba.plan(s.clone())["transparent"], false);
        assert_eq!(
            rgba.plan(s.clone())["est_peak_mib"],
            rgb.plan(s.clone())["est_peak_mib"]
        );
        rgba.export(s.clone());
        rgb.export(s);
        assert!(rgba.file(rel) == rgb.file(rel), "{rel}");
        let color = image::open(rgba.project.join(rel)).unwrap().color();
        assert_eq!(color, ColorType::Rgb8, "{rel}");
    }
    assert!(rgba.manifest_export().get("keep_alpha").is_none());
}

// ------------------------------------------------------------------ FR-EXP-37

#[test]
fn fr_exp_37_the_setting_is_saved_and_left_alone_when_omitted() {
    let t = setup_token();
    let set = |s: Value| {
        t.core
            .dispatch("export_set_settings", json!({"settings": s}))
            .unwrap()
    };
    let out = set(settings(Some(64.0), None, "png"));
    assert!(out.get("keep_alpha").is_none(), "never set: {out}");
    assert_eq!(
        set(keep(settings(Some(64.0), None, "png"), false))["keep_alpha"],
        false
    );
    // Left out: the project's value, not the default.
    assert_eq!(set(settings(Some(64.0), None, "webp"))["keep_alpha"], false);
    t.core.dispatch("project_close", json!({})).unwrap();
    t.core
        .dispatch("project_open", json!({"path": t.project}))
        .unwrap();
    t.core
        .dispatch("project_prefetch_original", json!({}))
        .unwrap();
    let after = t.core.dispatch("export_get_settings", json!({})).unwrap();
    assert_eq!(
        (&after["keep_alpha"], &after["format"]),
        (&json!(false), &json!("webp"))
    );
    assert_eq!(t.manifest_export()["keep_alpha"], false);
    // On again wins over the saved value.
    t.export(keep(settings(None, None, "png"), true));
    assert_eq!(t.manifest_export()["keep_alpha"], true);
    t.rgba("exports/Shield.png");
}

/// Export as, Save as and an agent's export (all one-off starts): the project's value when they
/// don't say, their own for one export when they do.
#[test]
fn fr_exp_37_one_off_exports_follow_the_projects_setting() {
    let t = setup_token();
    t.export(keep(settings(None, None, "png"), false));
    let color = |path: PathBuf| image::open(path).unwrap().color();
    let out = t.dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let start = |input: Value| t.core.dispatch("export_start", input).unwrap();
    let plain = settings(None, None, "png");
    let webp = t.project.join("exports/Shield.webp");

    start(json!({"settings": plain, "format_override": "webp", "replace": true}));
    assert_eq!(color(webp.clone()), ColorType::Rgb8);
    start(json!({"settings": plain, "dest": out.join("a.png")}));
    assert_eq!(color(out.join("a.png")), ColorType::Rgb8);

    let on = keep(plain.clone(), true);
    start(json!({"settings": on, "format_override": "webp", "replace": true}));
    assert_eq!(color(webp), ColorType::Rgba8);
    start(json!({"settings": on, "dest": out.join("b.png")}));
    assert_eq!(color(out.join("b.png")), ColorType::Rgba8);
    start(json!({"settings": on, "dest": out.join("b.jpg")}));
    assert_eq!(color(out.join("b.jpg")), ColorType::Rgb8);
    assert_eq!(t.manifest_export()["keep_alpha"], false, "one-off");
}

// ------------------------------------------------------------------ FR-EXP-38

fn assert_alpha_is_the_tokens(out: &RgbaImage) {
    for ((x, y, got), want) in out.enumerate_pixels().zip(token().pixels()) {
        assert_eq!(got.0[3], want.0[3], "alpha at {x},{y}");
    }
}

#[test]
fn fr_exp_38_golden_f_an_edit_inside_the_outline() {
    let t = setup_token();
    let (patch, x, y) = axe_patch(96, 176);
    t.add_layer(&patch, x, y);
    let s = settings(None, None, "png");
    assert!(!t.warns(s.clone()));
    t.export(s);
    let out = t.rgba("exports/Shield.png");
    assert_alpha_is_the_tokens(&out);
    assert_eq!(out.get_pixel(130, 128).0, [170, 170, 215, 255], "the blade");
    assert_golden_rgba("f-alpha-edit-inside", &out);
}

#[test]
fn fr_exp_38_golden_g_an_edit_across_the_outline_is_cut_there_and_warns() {
    let t = setup_token();
    let (patch, x, y) = axe_patch(190, 244);
    let id = t.add_layer(&patch, x, y);
    let s = settings(None, None, "png");
    let warning = &t.plan(s.clone())["warnings"][0];
    assert_eq!(
        (warning["code"].as_str(), warning["message"].as_str()),
        (
            Some("edit_outside"),
            Some("Part of an edit lies outside the outline and won't be exported.")
        )
    );
    assert!(t.warns(settings(Some(64.0), Some(32), "webp")), "any size");
    // Nothing is cut when the whole flatten is exported.
    assert!(!t.warns(settings(None, None, "jpeg")));
    assert!(!t.warns(keep(s.clone(), false)));

    t.export(s.clone());
    let out = t.rgba("exports/Shield.png");
    assert_alpha_is_the_tokens(&out);
    assert_eq!(out.get_pixel(215, 128).0, [170, 170, 215, 255], "inside");
    assert_eq!(out.get_pixel(238, 128), token().get_pixel(238, 128), "cut");
    assert_golden_rgba("g-alpha-edit-across", &out);
    t.export(settings(Some(64.0), Some(32), "png"));
    assert_golden_rgba(
        "g-alpha-edit-across-half",
        &t.rgba("exports/Shield_32px.png"),
    );

    // The answer follows the stack: a hidden patch draws nothing, a missing one can't be checked
    // (and fails the export, FR-EXP-22).
    let edit = |visible: bool, opacity: f64| {
        let mut state = t.core.state();
        let layers = &mut state.project.as_mut().unwrap().manifest.layers;
        let l = layers.iter_mut().find(|l| l.id == id).unwrap();
        (l.visible, l.opacity) = (visible, opacity);
    };
    edit(false, 1.0);
    assert!(!t.warns(s.clone()));
    std::fs::remove_file(t.project.join(layer_file(id))).unwrap();
    edit(true, 1.0);
    assert!(t.warns(s.clone()), "known for this stack, not read again");
    edit(true, 0.9);
    assert!(!t.warns(s.clone()));
    t.start(s, true).unwrap();
    assert_eq!(t.last_event("export:failed")["code"], "layer_unreadable");
}

#[test]
fn fr_exp_38_the_plan_never_downloads_a_file_to_check_it() {
    let fs = Arc::new(crate::context::FakeFsAttributes::default());
    let t = setup_file("tokens", "Shield.png", &png(token()), |ctx| {
        ctx.fs = Box::new(fs.clone());
    });
    let (patch, x, y) = axe_patch(190, 244);
    let id = t.add_layer(&patch, x, y);
    let base = t.core.state().project.as_ref().unwrap().base_path();
    let (calls, s) = (
        fs.hydrate_calls.load(Ordering::SeqCst),
        settings(None, None, "png"),
    );
    for file in [base.unwrap(), t.project.join(layer_file(id))] {
        fs.cloud_only.lock().unwrap().insert(file.clone());
        assert!(!t.warns(s.clone()), "{}", file.display());
        fs.cloud_only.lock().unwrap().remove(&file);
    }
    assert_eq!(fs.hydrate_calls.load(Ordering::SeqCst), calls);
    assert!(t.warns(s));
}

// ------------------------------------------------------------------ FR-EXP-39

#[test]
fn fr_exp_39_the_plan_says_transparent_once_the_image_is_decoded() {
    let t = setup_token();
    let s = settings(None, None, "webp");
    assert_eq!(t.plan(s.clone())["transparent"], true);
    t.core.state().project.as_ref().unwrap().decoded.release();
    assert_eq!(t.plan(s.clone())["transparent"], Value::Null);
    assert!(
        !t.core
            .state()
            .project
            .as_ref()
            .unwrap()
            .decoded
            .is_started(),
        "a plan never starts the decode"
    );
}

#[test]
fn fr_exp_39_the_estimate_counts_alpha_and_the_second_read() {
    use super::super::settings::{ExportFormat, est_peak_mib, est_peak_mib_alpha};
    let sized = |target| {
        let grid = pf_imaging::GridInput::PxPerSquare(140.0);
        pf_imaging::plan_size(4200, 5600, Some(grid), target).unwrap()
    };
    let (full, half) = (sized(None), sized(Some(70)));
    let alpha = |s, f, streamed| est_peak_mib_alpha(4200, 5600, s, f, streamed);
    let rgb = |s, f| est_peak_mib(4200, 5600, s, f);
    use ExportFormat::{Png, Webp};
    // 67.3 MiB decoded + strips; + 89.7 MiB full RGBA; + 44.9 MiB for the first pass.
    assert_eq!(alpha(&full, Png, true), 88);
    assert_eq!(alpha(&half, Png, true), 202);
    for (sizing, format) in [(&full, Png), (&half, Png), (&full, Webp), (&half, Webp)] {
        assert!(alpha(sizing, format, true) > rgb(sizing, format).min(90));
        assert!(alpha(sizing, format, false) >= alpha(sizing, format, true));
    }
    // A base that can't be streamed is in memory whole while it is flattened.
    assert_eq!(alpha(&full, Png, false), 170);
}

#[test]
fn fr_exp_39_a_base_changed_since_the_decode_fails_and_leaves_nothing() {
    let t = setup_token();
    let (base, layer) = {
        let state = t.core.state();
        let p = state.project.as_ref().unwrap();
        (p.base_path().unwrap(), p.manifest.layers[0].id)
    };
    let mut other = token();
    other.put_pixel(128, 128, Rgba([1, 2, 3, 255]));
    let failed = || {
        for (px, target, format) in [(None, None, "png"), (Some(64.0), Some(32), "webp")] {
            t.start(settings(px, target, format), true).unwrap();
            let e = t.last_event("export:failed");
            assert_eq!(e["code"], "layer_unreadable");
            assert_eq!(e["detail"]["layer_id"], json!(layer));
            assert!(t.exports().is_empty(), "{:?}", t.exports());
        }
    };
    std::fs::write(&base, png(other)).unwrap();
    failed();
    std::fs::write(&base, png(RgbaImage::new(8, 8))).unwrap();
    failed();
    std::fs::remove_file(&base).unwrap();
    failed();
}

/// The WebP seam, cancel and an allocation failure on the path that keeps transparency.
#[test]
fn fr_exp_12_20_23_the_alpha_path_falls_back_cancels_and_runs_out_of_memory() {
    let t = setup_token();
    let s = settings(None, None, "webp");
    let webp = |lossy: fn() -> EncodeError| ExportSeams {
        webp: Arc::new(FakeWebp {
            lossy,
            calls: AtomicUsize::new(0),
        }),
        ..ExportSeams::default()
    };
    t.seams(webp(|| EncodeError::OutOfMemory));
    t.start(s.clone(), true).unwrap();
    assert_eq!(t.last_event("export:failed")["code"], "out_of_memory");
    assert!(t.exports().is_empty());

    for (px, target) in [(None, None), (Some(64.0), Some(32))] {
        for format in ["png", "webp"] {
            t.seams(ExportSeams {
                cancel_after_progress: Some(2),
                ..ExportSeams::default()
            });
            let canceled = t.events("export:canceled").len();
            t.start(settings(px, target, format), true).unwrap();
            assert_eq!(t.events("export:canceled").len(), canceled + 1);
            assert!(t.exports().is_empty());
        }
    }

    t.seams(webp(|| EncodeError::PartitionOverflow));
    assert_eq!(t.export(s)["fallback"], "lossless");
    for (got, want) in t.rgba("exports/Shield.webp").pixels().zip(token().pixels()) {
        // libwebp clears the colour under alpha 0.
        assert!(got == want || (got.0[3], want.0[3]) == (0, 0));
    }
}
