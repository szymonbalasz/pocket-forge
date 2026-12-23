//! Creature size in the export settings (FR-PRE-19..21, FR-EXP-04, 06, 07, 25, 26, #79).

use image::Rgba;

use super::*;
use crate::region_edit::job_tests::Lab;

fn png_rgba(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    RgbaImage::from_fn(w, h, |x, y| {
        let inside = x > w / 8 && x < w - w / 8 && y > h / 8 && y < h - h / 8;
        Rgba([(x % 256) as u8, (y % 256) as u8, 90, u8::from(inside) * 255])
    })
    .write_to(&mut io::Cursor::new(&mut out), image::ImageFormat::Png)
    .unwrap();
    out
}

fn token(w: u32, h: u32) -> T {
    setup_file("tokens", "Ogre.png", &png_rgba(w, h), |_| {})
}

/// A token project with no image yet, open.
fn empty_token() -> T {
    let mut t = setup();
    let out = t
        .core
        .dispatch(
            "gen_project_create",
            json!({"section": "tokens", "name": "Ogre"}),
        )
        .unwrap();
    t.project = PathBuf::from(out["path"].as_str().unwrap());
    t.reopen();
    t
}

/// No grid, with a creature size (a number or null).
fn sized(size: Value, target: Option<i64>) -> Value {
    let mut s = settings(None, target, "png");
    s["creature_size"] = size;
    s
}

fn px(v: &Value) -> (Option<f64>, Option<i64>) {
    (
        v["source_px_per_square"].as_f64(),
        v["target_px_per_square"].as_i64(),
    )
}

impl T {
    fn cmd(&self, name: &str, s: Value) -> Result<Value, crate::error::CoreError> {
        self.core.dispatch(name, json!({ "settings": s }))
    }

    fn get(&self) -> Value {
        self.core
            .dispatch("export_get_settings", json!({}))
            .unwrap()
    }

    fn reopen(&self) {
        self.core.dispatch("project_close", json!({})).unwrap();
        self.core
            .dispatch("project_open", json!({"path": self.project}))
            .unwrap();
    }

    fn drop_base(&self, name: &str, bytes: &[u8]) -> Value {
        let src = self.dir.path().join(name);
        std::fs::write(&src, bytes).unwrap();
        self.core
            .dispatch("project_base_from_file", json!({"path": src}))
            .unwrap()
    }

    fn changes(&self) -> Vec<Value> {
        self.events("export:settings-changed")
    }

    fn restore(&self, rev: &Value) {
        self.core
            .dispatch("project_restore_revision", json!({"rev_id": rev}))
            .unwrap();
    }

    fn head(&self) -> Value {
        json!(
            self.core
                .state()
                .project
                .as_ref()
                .unwrap()
                .manifest
                .head_revision
        )
    }

    fn write_export_record(&self, record: Value) {
        self.core.dispatch("project_close", json!({})).unwrap();
        let path = self.project.join("project.json");
        let mut m: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        m["export"] = record;
        std::fs::write(&path, serde_json::to_vec(&m).unwrap()).unwrap();
        self.reopen();
    }
}

#[test]
fn fr_pre_20_every_size_gives_its_source_and_export_size() {
    let t = token(256, 256);
    let tall = token(204, 255);
    for (size, out) in [(0.5, 70), (1.0, 140), (2.0, 280), (3.0, 420), (4.0, 560)] {
        let s = sized(json!(size), Some(140));
        let set = t.cmd("export_set_settings", s.clone()).unwrap();
        assert_eq!(px(&set), (Some(256.0 / size), Some(140)), "{size}");
        let plan = t.cmd("export_plan", s.clone()).unwrap();
        assert_eq!(
            (&plan["width"], &plan["height"]),
            (&json!(out), &json!(out))
        );
        assert_eq!(plan["path"], "exports/Ogre_140px.png");
        // 4:5: the long side fills the squares.
        let plan = tall.cmd("export_plan", s).unwrap();
        assert_eq!(
            (&plan["width"], &plan["height"]),
            (&json!(out * 4 / 5), &json!(out)),
            "{size}"
        );
    }
}

#[test]
fn fr_pre_19_a_map_or_an_item_has_no_creature_size() {
    for section in ["maps", "items"] {
        let t = setup_file(section, "Ogre.png", &png_rgba(64, 64), |_| {});
        for cmd in ["export_set_settings", "export_plan", "export_start"] {
            let e = t.cmd(cmd, sized(json!(1), Some(140))).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidSettings, "{section} {cmd}");
            assert_eq!(e.field.as_deref(), Some("creature_size"), "{section} {cmd}");
            t.cmd(cmd, sized(Value::Null, None)).unwrap();
        }
    }
}

#[test]
fn fr_pre_19_other_numbers_fail_with_the_values_allowed() {
    let t = token(64, 64);
    for bad in [json!(0), json!(1.5), json!(5)] {
        let e = t.cmd("export_set_settings", sized(bad, None)).unwrap_err();
        assert_eq!(e.field.as_deref(), Some("creature_size"));
        assert_eq!(
            e.detail["limit"]["one_of"],
            json!([0.5, 1.0, 2.0, 3.0, 4.0])
        );
    }
}

#[test]
fn fr_exp_06_r170_left_out_is_the_projects_own_and_null_is_none() {
    let t = token(256, 256);
    let grid = |size: Option<Value>| {
        let mut s = settings(Some(64.0), Some(128), "png");
        if let Some(v) = size {
            s["creature_size"] = v;
        }
        s
    };
    t.cmd("export_set_settings", sized(json!(2), Some(140)))
        .unwrap();
    // Every command, and the grid is ignored but kept.
    let plan = t.cmd("export_plan", grid(None)).unwrap();
    assert_eq!(plan["width"], 256, "128 px a square, 2 squares");
    let set = t.cmd("export_set_settings", grid(None)).unwrap();
    assert_eq!(set["creature_size"], 2.0);
    assert_eq!(set["grid"]["source_px_per_square"], 64.0);
    t.start(grid(None), false).unwrap();
    assert_eq!(t.last_event("export:done")["width"], 256);
    assert_eq!(t.manifest_export()["creature_size"], 2.0);
    // Null: the grid counts, for this plan only.
    let plan = t.cmd("export_plan", grid(Some(Value::Null))).unwrap();
    assert_eq!(plan["width"], 512);
    assert_eq!(t.get()["creature_size"], 2.0);
}

#[test]
fn fr_exp_30_31_export_as_and_save_as_take_the_projects_size() {
    let t = token(256, 256);
    t.cmd("export_set_settings", sized(json!(2), Some(140)))
        .unwrap();
    let dest = t.dir.path().join("Mine.png");
    // The size left out: the project's own, here too.
    for extra in [json!({"format_override": "webp"}), json!({"dest": dest})] {
        let mut input = json!({"settings": settings(None, Some(140), "png")});
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        t.core.dispatch("export_start", input).unwrap();
        let done = t.last_event("export:done");
        assert_eq!(
            (&done["width"], &done["height"]),
            (&json!(280), &json!(280))
        );
    }
    assert_eq!(t.exports(), ["Ogre_140px.webp"]);
    assert!(dest.is_file());
}

#[test]
fn fr_pre_20_use_the_grid_with_and_without_a_grid() {
    let t = token(256, 256);
    let mut with_grid = sized(json!(1), Some(128));
    with_grid["grid"]["source_px_per_square"] = json!(64);
    t.cmd("export_set_settings", with_grid.clone()).unwrap();
    with_grid["creature_size"] = Value::Null;
    let set = t.cmd("export_set_settings", with_grid).unwrap();
    assert_eq!(px(&set), (Some(64.0), Some(128)), "the kept grid counts");
    // No grid: a target has no source, so it has to go too.
    let e = t
        .cmd("export_set_settings", sized(Value::Null, Some(140)))
        .unwrap_err();
    assert_eq!(
        e.detail["limit"],
        json!({"requires": "source_px_per_square"})
    );
    let set = t
        .cmd("export_set_settings", sized(Value::Null, None))
        .unwrap();
    assert_eq!(px(&set), (None, None));
    // The size that was saved is cleared on disk as well.
    t.cmd("export_set_settings", sized(json!(3), None)).unwrap();
    t.reopen();
    assert_eq!(t.get()["creature_size"], 3.0);
    t.cmd("export_set_settings", sized(Value::Null, None))
        .unwrap();
    t.reopen();
    assert_eq!(t.get()["creature_size"], Value::Null);
}

#[test]
fn fr_exp_04_25_settings_with_no_image_are_kept_until_the_first_image() {
    let t = empty_token();
    let s = sized(json!(2), Some(140));
    // Ranges are checked; the limits that need the image are not.
    for (bad, field) in [
        (sized(json!(2), Some(5000)), "target_px_per_square"),
        (sized(json!(7), Some(140)), "creature_size"),
        (sized(Value::Null, Some(140)), "target_px_per_square"),
        (settings(Some(4.0), None, "png"), "source_px_per_square"),
    ] {
        let e = t.cmd("export_set_settings", bad).unwrap_err();
        assert_eq!(e.field.as_deref(), Some(field));
    }
    let set = t.cmd("export_set_settings", s.clone()).unwrap();
    assert_eq!(px(&set), (None, Some(140)), "no image, no source");
    for cmd in ["export_plan", "export_start"] {
        let e = t.cmd(cmd, s.clone()).unwrap_err();
        assert_eq!(e.code, ErrorCode::NoImage, "{cmd}");
    }
    // Committed by the debounced save like any others, and there after a reopen.
    let seq = t.seq();
    t.clock.advance(Duration::from_secs(3));
    assert!(super::super::commands::flush_settings_if_due(&t.core).unwrap());
    assert_eq!(t.seq(), seq + 1);
    t.reopen();
    assert_eq!(px(&t.get()), (None, Some(140)));
    assert_eq!(t.get()["creature_size"], 2.0);

    t.drop_base("ogre.png", &png_rgba(1024, 1024));
    assert_eq!(px(&t.get()), (Some(512.0), Some(140)));
    let plan = t.cmd("export_plan", s).unwrap();
    assert_eq!(
        (&plan["width"], &plan["height"]),
        (&json!(280), &json!(280))
    );
}

#[test]
fn fr_exp_07_a_size_or_a_grid_is_a_source_before_the_first_image() {
    let has = |s: Value| {
        serde_json::from_value::<super::super::ExportSettings>(s)
            .unwrap()
            .has_source()
    };
    assert!(has(sized(json!(0.5), None)));
    assert!(has(settings(Some(64.0), None, "png")));
    assert!(!has(settings(None, None, "png")));
    assert!(!has(sized(Value::Null, None)));
}

#[test]
fn fr_exp_26_cells_with_no_image_have_no_source() {
    let t = empty_token();
    let s =
        json!({"grid": {"mode": "cells", "cols": 4}, "target_px_per_square": 70, "format": "png"});
    let set = t.cmd("export_set_settings", s).unwrap();
    assert_eq!(px(&set), (None, Some(70)));
}

#[test]
fn fr_pre_21_fr_exp_26_a_new_base_image_and_its_undo_send_the_source() {
    let t = empty_token();
    t.cmd("export_set_settings", sized(json!(2), Some(140)))
        .unwrap();
    let ev = |source: Value| json!({"source": source, "target": 140});
    assert_eq!(t.changes(), [ev(Value::Null)]);
    let r0 = t.head();
    t.drop_base("one.png", &png_rgba(256, 256));
    let r1 = t.head();
    t.drop_base("two.png", &png_rgba(512, 256));
    // The same long side: nothing changed, nothing sent.
    t.drop_base("three.png", &png_rgba(512, 512));
    t.restore(&r1);
    t.restore(&r0);
    assert_eq!(
        t.changes()[1..],
        [
            ev(json!(128.0)),
            ev(json!(256.0)),
            ev(json!(128.0)),
            ev(Value::Null)
        ]
    );
}

#[test]
fn fr_pre_21_a_drop_sends_the_source_before_anything_read_the_settings() {
    let t = token(256, 256);
    t.cmd("export_set_settings", sized(json!(1), Some(140)))
        .unwrap();
    t.reopen();
    let before = t.changes().len();
    t.drop_base("two.png", &png_rgba(512, 512));
    assert_eq!(
        t.changes()[before..],
        [json!({"source": 512.0, "target": 140})]
    );
}

#[test]
fn fr_exp_08_a_size_that_no_longer_fits_a_new_image_says_so_in_the_plan() {
    let t = token(256, 256);
    let s = sized(json!(4), Some(140));
    t.cmd("export_set_settings", s.clone()).unwrap();
    t.drop_base("small.png", &png_rgba(64, 64));
    // 16 px a square: 140 is 8.75 times that. The saved values stay, so the panel shows them.
    assert_eq!(px(&t.get()), (Some(16.0), Some(140)));
    let e = t.cmd("export_plan", s).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("scale"));
    assert_eq!(e.detail["limit"], json!({"max": 4.0}));
}

#[test]
fn fr_exp_25_a_project_that_never_had_a_size_never_gets_the_field() {
    let old = json!({"grid": {"mode": "px", "source_px_per_square": 64.0},
        "target_px_per_square": 128, "format": "png"});
    let t = token(256, 256);
    let u = token(256, 256);
    t.write_export_record(old.clone());
    u.write_export_record(old.clone());
    for t in [&t, &u] {
        t.core
            .dispatch("project_prefetch_original", json!({}))
            .unwrap();
        assert!(t.get().get("creature_size").is_none());
    }
    t.start(old.clone(), false).unwrap();
    // The panel says "Use the grid" by sending null.
    let mut none = old;
    none["creature_size"] = Value::Null;
    let seq = u.seq();
    u.cmd("export_set_settings", none.clone()).unwrap();
    assert!(u.core.state().exp.pending_since.is_none(), "not an edit");
    u.start(none, false).unwrap();
    assert_eq!(u.seq(), seq + 1, "only `last` is committed");
    for t in [&t, &u] {
        assert!(t.manifest_export().get("creature_size").is_none());
    }
    let bytes = |t: &T| std::fs::read(t.project.join("exports/Ogre_128px.png")).unwrap();
    assert_eq!(bytes(&t), bytes(&u));
}

#[test]
fn fr_pre_19_a_stored_size_that_means_nothing_here_never_blocks_the_export() {
    let record = |size: Value| {
        json!({"grid": {"mode": "px"}, "creature_size": size,
            "target_px_per_square": null, "format": "png"})
    };
    let map = setup_file("maps", "Ogre.png", &png_rgba(64, 64), |_| {});
    let token = token(64, 64);
    for (t, size) in [(&map, json!(2)), (&token, json!(9)), (&token, json!("big"))] {
        t.write_export_record(record(size));
        assert_eq!(px(&t.get()), (None, None));
        t.cmd("export_plan", settings(None, None, "png")).unwrap();
        t.cmd("export_set_settings", settings(None, None, "jpeg"))
            .unwrap();
    }
}

#[test]
fn fr_pre_20_settings_before_the_first_pick_export_at_280_by_280() {
    let mut lab = Lab::new();
    let made = lab
        .core
        .dispatch(
            "gen_project_create",
            json!({"section": "tokens", "name": "Ogre"}),
        )
        .unwrap();
    lab.close();
    lab.project_dir = PathBuf::from(made["path"].as_str().unwrap());
    lab.open();
    let run = |name: &str, input: Value| lab.core.dispatch(name, input).unwrap();
    let s = sized(json!(2), Some(140));
    run("export_set_settings", json!({ "settings": s }));
    let draft = json!({
        "model_id": "fake-gen-wh", "controls": {}, "seed": null,
        "size": {"mode": "ratio", "aspect": "1:1", "long_side": 1024},
        "structure": null, "references": null,
        "typed_prompt": "an ogre with a club", "final_prompt": "an ogre with a club",
    });
    lab.clock.advance(Duration::from_secs(60));
    let est = run("gen_job_estimate", json!({ "draft": draft }));
    let job = run(
        "gen_job_submit",
        json!({"draft": draft, "estimate_id": est["estimate_id"], "confirmations": est["needs"]}),
    )["job_id"]
        .clone();
    lab.drive();
    let candidate = lab.candidates(job.as_str().unwrap().parse().unwrap())[0].id;
    run(
        "gen_candidate_pick",
        json!({"job_id": job, "candidate_id": candidate}),
    );
    assert_eq!(
        lab.events_named("export:settings-changed").last(),
        Some(&json!({"source": 512.0, "target": 140}))
    );
    run("project_prefetch_original", json!({}));
    run("export_start", json!({ "settings": s }));
    let file = lab.project_dir.join("exports/Ogre_140px.png");
    assert_eq!(image::image_dimensions(file).unwrap(), (280, 280));
}
