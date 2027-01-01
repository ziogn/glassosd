//! Integration tests for the theme and font configuration modules, mirroring
//! tests/tst_themeconfig.cpp and tests/tst_fontconfig.cpp and covering the
//! embedded themes and colour parsing.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::tempdir;

use notihub_core::config::Config;
use notihub_core::font::{
    family_available, FontConfig, FontRegion, FontRole, DEFAULT_BODY_SIZE, DEFAULT_BODY_SPACING,
    DEFAULT_BODY_WEIGHT, DEFAULT_TITLE_SIZE, DEFAULT_TITLE_SPACING, DEFAULT_TITLE_WEIGHT,
};
use notihub_core::paths;
use notihub_core::theme::{
    builtin_theme_json, parse_color, Rgba, Theme, ThemeConfig, ThemePaths, ThemeTokens,
    ThemeLoadErrorKind, BUILTIN_THEME_NAMES, DEFAULT_ACCENT, DEFAULT_ACCENT_RGBA, STYLE_SPECS,
};

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn appearance_paths(root: &Path, dirs: &[&Path]) -> ThemePaths {
    ThemePaths::with_dirs(root.join("config"), dirs.iter().map(|d| d.to_path_buf()))
}

// ---------------------------------------------------------------------------
// Colour parsing
// ---------------------------------------------------------------------------

#[test]
fn colour_parsing_supports_documented_forms() {
    assert_eq!(parse_color("#abc"), Some(Rgba::new(0xaa, 0xbb, 0xcc, 1.0)));
    assert_eq!(parse_color("#AABBCC"), Some(Rgba::new(0xaa, 0xbb, 0xcc, 1.0)));
    assert_eq!(parse_color("#112233"), Some(Rgba::new(0x11, 0x22, 0x33, 1.0)));
    let c = parse_color("#11223380").unwrap();
    assert_eq!((c.r, c.g, c.b), (0x11, 0x22, 0x33));
    assert!((c.a - 128.0 / 255.0).abs() < 1e-9);
    assert_eq!(parse_color("#112233ff"), Some(Rgba::new(0x11, 0x22, 0x33, 1.0)));
    assert_eq!(parse_color("rgb(10, 20, 30)"), Some(Rgba::new(10, 20, 30, 1.0)));
    assert_eq!(parse_color("rgba(10, 20, 30, 0.5)"), Some(Rgba::new(10, 20, 30, 0.5)));
    assert_eq!(parse_color("RGBA(10,20,30,128)"), Some(Rgba::new(10, 20, 30, 128.0 / 255.0)));
    assert_eq!(parse_color("  #010203  "), Some(Rgba::new(1, 2, 3, 1.0)));
    assert_eq!(parse_color("transparent"), Some(Rgba::TRANSPARENT));
    assert_eq!(parse_color("white"), Some(Rgba::WHITE));
    assert_eq!(parse_color("#12"), None);
    assert_eq!(parse_color("#1234567"), None);
    assert_eq!(parse_color("red-ish"), None);
    assert_eq!(parse_color(""), None);
    assert_eq!(parse_color("rgba(1, 2, 3)"), Some(Rgba::new(1, 2, 3, 1.0)));
    assert_eq!(parse_color("rgb(1, 2, 3, 0.25)"), Some(Rgba::new(1, 2, 3, 0.25)));
}

// ---------------------------------------------------------------------------
// Theme loading and lookup
// ---------------------------------------------------------------------------

#[test]
fn theme_search_order_and_name() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("user-config/themes");
    let d1 = root.join("user-data/themes");
    let d2 = root.join("system/themes");
    write_file(&d0.join("nord.json"), r##"{"accent":"#111111"}"##);
    write_file(&d1.join("nord.json"), r##"{"accent":"#222222"}"##);
    write_file(&d2.join("rose.json"), r##"{"accent":"#333333"}"##);
    let paths = appearance_paths(root, &[&d0, &d1, &d2]);

    let theme = Theme::load("nord", &paths);
    assert!(theme.loaded());
    assert_eq!(theme.name(), "nord");
    assert_eq!(theme.path(), Some(d0.join("nord.json").as_path()));
    assert_eq!(theme.color("accent", Rgba::BLACK), Rgba::new(0x11, 0x11, 0x11, 1.0));
    assert!(theme.errors().is_empty());

    let rose = Theme::load("rose", &paths);
    assert!(rose.loaded());
    assert_eq!(rose.name(), "rose");
    assert_eq!(rose.path(), Some(d2.join("rose.json").as_path()));

    // A request without .json resolves NAME.json; a direct file name also works.
    let direct = Theme::load("rose.json", &paths);
    assert!(direct.loaded());
    assert_eq!(direct.path(), Some(d2.join("rose.json").as_path()));
    assert_eq!(direct.name(), "rose");
}

#[test]
fn theme_invalid_json_reports_byte_offset_and_falls_back() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes0");
    let d1 = root.join("themes1");
    let bad = "{\n  \"accent\": }\n}\n";
    write_file(&d0.join("broken.json"), bad);
    write_file(&d1.join("broken.json"), r##"{"accent":"#010203"}"##);
    let paths = appearance_paths(root, &[&d0, &d1]);

    let theme = Theme::load("broken", &paths);
    assert!(theme.loaded());
    assert_eq!(theme.name(), "broken");
    assert_eq!(theme.path(), Some(d1.join("broken.json").as_path()));
    assert_eq!(theme.color("accent", Rgba::BLACK), Rgba::new(1, 2, 3, 1.0));
    assert_eq!(theme.errors().len(), 1);
    let err = &theme.errors()[0];
    assert_eq!(err.kind, ThemeLoadErrorKind::InvalidJson);
    assert_eq!(err.path, d0.join("broken.json"));
    assert_eq!(err.line, 2);
    assert_eq!(err.offset, bad.find('}').unwrap());
    assert_eq!(bad.as_bytes()[err.offset], b'}');
    assert!(err.message.contains("not valid JSON at offset"));
    assert!(err.message.contains(&err.offset.to_string()));

    // Every candidate invalid: built-in defaults apply but errors are reported.
    write_file(&d0.join("bad.json"), "{ not json");
    write_file(&d1.join("bad.json"), "not json either");
    let bad_theme = Theme::load("bad", &paths);
    assert!(!bad_theme.loaded());
    assert_eq!(bad_theme.path(), None);
    assert_eq!(bad_theme.name(), "");
    assert!(bad_theme.values().is_empty());
    assert_eq!(bad_theme.errors().len(), 2);
    assert_eq!(bad_theme.color("accent", Rgba::BLACK), Rgba::BLACK);
    let tokens = ThemeTokens::from_theme(&bad_theme, true);
    assert_eq!(tokens.accent, DEFAULT_ACCENT_RGBA);

    // Non-object root is reported and skipped.
    write_file(&d0.join("arr.json"), "[1, 2, 3]");
    let arr = Theme::load("arr", &paths);
    assert!(!arr.loaded());
    assert_eq!(arr.errors().len(), 1);
    assert_eq!(arr.errors()[0].kind, ThemeLoadErrorKind::NotObject);
    assert!(arr.errors()[0].message.contains("JSON object"));
}

#[test]
fn theme_missing_falls_back_and_empty_request_uses_config_theme_json() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    fs::create_dir_all(&d0).unwrap();
    let paths = appearance_paths(root, &[&d0]);

    let missing = Theme::load("missing", &paths);
    assert!(!missing.loaded());
    assert!(missing.errors().is_empty());
    assert_eq!(ThemeTokens::from_theme(&missing, true).radius_card, 16);

    // Empty request looks at config_dir/theme.json (notihub legacy location).
    let config_theme = root.join("config").join("theme.json");
    write_file(&config_theme, r##"{"accent":"#abcdef"}"##);
    let legacy = Theme::load("", &paths);
    assert!(legacy.loaded());
    assert_eq!(legacy.name(), "theme");
    assert_eq!(legacy.path(), Some(config_theme.as_path()));
    assert_eq!(legacy.color("accent", Rgba::BLACK), Rgba::new(0xab, 0xcd, 0xef, 1.0));
}

#[test]
fn theme_absolute_request_and_from_config() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("themes");
    let custom = root.join("elsewhere").join("custom.json");
    write_file(&custom, r##"{"displayName":"Custom","accent":"#010203"}"##);
    let paths = appearance_paths(root, &[&dir]);
    let abs = custom.to_string_lossy().to_string();
    let theme = Theme::load(&abs, &paths);
    assert!(theme.loaded());
    assert_eq!(theme.name(), "custom");
    assert_eq!(theme.path(), Some(custom.as_path()));
    assert_eq!(theme.requested(), abs);

    let rc = root.join("notihubrc");
    write_file(&rc, &format!("[Appearance]\nThemeFile={abs}\nTheme=light\n"));
    let from_rc = Theme::load_from_rc(&paths, rc.clone(), None);
    assert!(from_rc.loaded());
    assert_eq!(from_rc.color("accent", Rgba::BLACK), Rgba::new(1, 2, 3, 1.0));

    // Rewriting the rc and calling reload picks up the new request.
    write_file(&dir.join("nord.json"), r##"{"accent":"#123123"}"##);
    write_file(&rc, "[Appearance]\nThemeFile=nord\n");
    let mut reloading = Theme::load_from_rc(&paths, rc, None);
    assert_eq!(reloading.color("accent", Rgba::BLACK), Rgba::new(0x12, 0x31, 0x23, 1.0));
    let rev = reloading.revision();
    write_file(&dir.join("nord.json"), r##"{"accent":"#321321"}"##);
    reloading.reload();
    assert_eq!(reloading.revision(), rev + 1);
    assert_eq!(reloading.color("accent", Rgba::BLACK), Rgba::new(0x32, 0x13, 0x21, 1.0));
}

#[test]
fn theme_lookup_flat_nested_references_and_lists() {
    let theme = Theme::from_json_str(
        "lookup",
        r##"{
            "accent": "#123456",
            "text.primary": "#777777",
            "text": {"primary": "#eeeeee", "secondary": "rgba(1, 2, 3, 0.5)"},
            "card": {"background": "#010203", "sheen": true},
            "alias": "@accent",
            "chain": "@alias",
            "self": "@self",
            "deep": {"a": {"b": {"c": 7}}},
            "flag": true,
            "num": 24,
            "list": [{"color": "@accent", "x": 1.5, "nested": {"drop": 1}}, "plain", 3, null, "@accent"]
        }"##,
    )
    .unwrap();
    assert_eq!(theme.color("accent", Rgba::BLACK), Rgba::new(0x12, 0x34, 0x56, 1.0));
    // Flat root key wins over the nested value.
    assert_eq!(theme.color("text.primary", Rgba::BLACK), Rgba::new(0x77, 0x77, 0x77, 1.0));
    assert_eq!(theme.str("text.primary", ""), "#777777");
    // Nested dotted paths resolve when no flat key exists.
    assert_eq!(theme.color("card.background", Rgba::BLACK), Rgba::new(1, 2, 3, 1.0));
    assert_eq!(theme.color("text.secondary", Rgba::BLACK), Rgba::new(1, 2, 3, 0.5));
    assert!(theme.flag("card.sheen", false));
    // @key references are followed.
    assert_eq!(theme.color("alias", Rgba::BLACK), Rgba::new(0x12, 0x34, 0x56, 1.0));
    assert_eq!(theme.color("chain", Rgba::BLACK), Rgba::new(0x12, 0x34, 0x56, 1.0));
    assert_eq!(theme.lookup("self"), None);
    // Type strictness.
    assert_eq!(theme.num("deep.a.b.c", 0.0), 7.0);
    assert_eq!(theme.num("num", 0.0), 24.0);
    assert_eq!(theme.str("num", "fallback"), "fallback");
    assert_eq!(theme.num("flag", 9.0), 9.0);
    assert!(!theme.flag("num", false));
    assert_eq!(theme.color("num", Rgba::BLACK), Rgba::BLACK);
    // Lists resolve @ members and drop nested containers.
    let list = theme.list("list");
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].get("color").and_then(Value::as_str), Some("#123456"));
    assert_eq!(list[0].get("x").and_then(Value::as_f64), Some(1.5));
    assert!(list[0].get("nested").is_none());
    assert_eq!(list[1].as_str(), Some("plain"));
    assert_eq!(list[2].as_f64(), Some(3.0));
    assert_eq!(list[3].as_str(), Some("@accent"));
    assert!(theme.list("does.not.exist").is_empty());
}

#[test]
fn embedded_themes_and_tokens_defaults() {
    assert_eq!(BUILTIN_THEME_NAMES.len(), 10);
    for name in BUILTIN_THEME_NAMES {
        let json = builtin_theme_json(name).expect("embedded theme json");
        let parsed: Value = serde_json::from_str(json).unwrap();
        assert!(parsed.is_object(), "{name} should be an object");
        let theme = Theme::builtin(name).unwrap();
        assert!(theme.loaded());
        assert_eq!(theme.name(), name);
        let dark = ThemeTokens::from_theme(&theme, true);
        let light = ThemeTokens::from_theme(&theme, false);
        assert!(dark.radius_card >= 0);
        assert!(light.radius_card >= 0);
    }
    assert!(Theme::builtin("does-not-exist").is_none());

    // The built-in default (no file) resolves Style.qml fallbacks.
    let theme = Theme::builtin_default();
    let t = ThemeTokens::from_theme(&theme, true);
    assert_eq!(t.accent, DEFAULT_ACCENT_RGBA);
    assert_eq!(t.accent_on, Rgba::WHITE);
    assert_eq!(t.radius_card, 16);
    assert_eq!(t.radius_panel, 20);
    assert_eq!(t.spacing_padding, 12);
    assert_eq!(t.size_icon, 21);
    assert_eq!(t.motion_in, 225);
    assert_eq!(t.motion_out, 195);
    assert_eq!(t.shadow_blur, 40);
    assert!((t.shadow_opacity - 0.48).abs() < 1e-12);
    assert_eq!(t.chip_halo_width, 5);
    assert!((t.icon_dimmed_opacity - 0.32).abs() < 1e-12);

    // Theme values override the fallbacks; @ref works through tokens.
    let rose = Theme::builtin("rose").unwrap();
    let rt = ThemeTokens::from_theme(&rose, true);
    let accent = rose.color("accent", DEFAULT_ACCENT_RGBA);
    assert_eq!(rt.accent, accent);
    assert_eq!(rt.radius_card, rose.num("radius.card", 16.0).round() as i32);

    // Glass helper follows Style.glass semantics.
    let glass = Theme::builtin("glass-light").unwrap();
    let gt = ThemeTokens::from_theme(&glass, false);
    let opaque = gt.card_background_glass(false, 0.0);
    assert!((opaque.a - 1.0).abs() < 1e-9 || !gt.glass_enabled || gt.has_glass_fallback);
    let spots = &ThemeTokens::from_theme(&glass, false).background_spots;
    assert_eq!(spots.len(), 2);

    let soft = Theme::builtin("soft-neumorphic").unwrap();
    let st = ThemeTokens::from_theme(&soft, false);
    assert_eq!(st.shadow_layers.len(), 2);
    assert_eq!(st.pressed_shadow_layers.len(), 2);
    assert!(st.pressed_shadow_layers.iter().all(|l| l.inset));
}

// ---------------------------------------------------------------------------
// ThemeConfig: rc state, themes list, selection
// ---------------------------------------------------------------------------

#[test]
fn themeconfig_scan_and_state_from_rc() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("config/themes");
    let d1 = root.join("data/themes");
    write_file(&d0.join("nord.json"), r##"{"displayName":"  Nord Custom  ","accent":"#111111"}"##);
    write_file(&d1.join("nord.json"), r##"{"displayName":"Shadowed","accent":"#222222"}"##);
    write_file(&d1.join("material-dark.json"), r##"{"title":" Material "}"##);
    write_file(&d1.join("plain-name.json"), "{}");
    write_file(&d1.join("not-json.txt"), "ignored");
    write_file(&d1.join("bad.json"), "{oops");
    let rc = root.join("notihubrc");
    write_file(
        &rc,
        "[Other]\nKeep=yes\n\n[Appearance]\nThemeFile=nord\nTheme=light\nAccentColor=#abc\n",
    );
    let paths = appearance_paths(root, &[&d0, &d1]);
    let cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    assert_eq!(cfg.error(), "");
    assert_eq!(cfg.current_theme(), "nord");
    assert_eq!(cfg.color_scheme(), "light");
    assert!(cfg.accent_overridden());
    assert_eq!(cfg.accent_color(), "#aabbcc");

    let themes = cfg.themes();
    let names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["nord", "bad", "material-dark", "plain-name"]);
    let nord = &themes[0];
    assert_eq!(nord.title, "Nord Custom");
    assert_eq!(nord.path, d0.join("nord.json"));
    assert!(nord.selected);
    // Invalid JSON falls back to the base name as title.
    assert_eq!(themes[1].title, "bad");
    assert!(!themes[1].selected);
    assert_eq!(themes[2].title, "Material");
    assert!(!themes[2].selected);
    assert_eq!(themes[3].title, "plain-name");
}

#[test]
fn themeconfig_empty_rc_defaults() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    let rc = root.join("missingrc");
    let paths = appearance_paths(root, &[&d0]);
    let cfg = ThemeConfig::with_user_config(rc, paths);
    assert_eq!(cfg.error(), "");
    assert_eq!(cfg.current_theme(), "");
    assert_eq!(cfg.color_scheme(), "dark");
    assert!(!cfg.accent_overridden());
    assert_eq!(cfg.accent_color(), DEFAULT_ACCENT);
    let themes = cfg.themes();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0].name, "rose");
    assert!(!themes[0].selected);
    assert_eq!(cfg.changes().current_theme, 0);
}

#[test]
fn themeconfig_set_theme_and_clear_keep_other_keys() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    write_file(&d0.join("nord.json"), "{}");
    write_file(&d0.join("unreadable.json"), "{}");
    set_mode(&d0.join("unreadable.json"), 0o000);
    let rc = root.join("notihubrc");
    write_file(
        &rc,
        "[Other]\nKeep=yes\n\n[Appearance]\nThemeFile=nord\nTheme=light\nAccentColor=#abcdef\n",
    );
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    assert!(cfg.set_theme("rose"));
    assert_eq!(cfg.error(), "");
    assert_eq!(cfg.current_theme(), "rose");
    assert_eq!(cfg.changes().current_theme, 1);
    assert_eq!(cfg.changes().themes, 1);
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("ThemeFile=rose"));
    assert!(!text.contains("rose.json"));
    assert!(text.contains("Theme=light"));
    assert!(text.contains("AccentColor=#abcdef"));
    assert!(text.contains("Keep=yes"));
    let themes = cfg.themes();
    assert!(themes.iter().find(|t| t.name == "nord").unwrap().selected == false);
    assert!(themes.iter().find(|t| t.name == "rose").unwrap().selected);

    assert!(cfg.set_theme(""));
    assert_eq!(cfg.error(), "");
    assert_eq!(cfg.current_theme(), "");
    let reloaded = Config::with_user_path(rc.clone());
    assert!(reloaded.get_user("Appearance", "ThemeFile").is_none());
    assert_eq!(reloaded.get_user("Other", "Keep").as_deref(), Some("yes"));
    assert_eq!(reloaded.get_user("Appearance", "Theme").as_deref(), Some("light"));
    assert_eq!(reloaded.get_user("Appearance", "AccentColor").as_deref(), Some("#abcdef"));
    assert!(cfg.themes().iter().all(|t| !t.selected));
}

#[test]
fn themeconfig_absolute_themefile_selected_by_canonical_path() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes0");
    let d1 = root.join("themes1");
    write_file(&d0.join("nord.json"), "{}");
    write_file(&d1.join("rose.json"), "{}");
    write_file(&d1.join("material-dark.json"), "{}");
    let abs = d1.join("rose.json");
    let rc = root.join("notihubrc");
    write_file(&rc, &format!("[Appearance]\nThemeFile={}\n", abs.display()));
    let paths = appearance_paths(root, &[&d0, &d1]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert_eq!(cfg.current_theme(), abs.to_string_lossy());
    let rose = cfg.themes().iter().find(|t| t.name == "rose").unwrap().clone();
    assert!(rose.selected);
    assert!(!cfg.themes().iter().find(|t| t.name == "material-dark").unwrap().selected);
    assert!(cfg.style_editable());
    assert_eq!(PathBuf::from(cfg.style_path()), abs);

    // Selecting by name writes the relative name, not the absolute path.
    assert!(cfg.set_theme("rose"));
    let reloaded = Config::with_user_path(rc.clone());
    assert_eq!(reloaded.get_user("Appearance", "ThemeFile").as_deref(), Some("rose"));
}

#[test]
fn themeconfig_color_scheme_and_accent() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    assert!(cfg.set_color_scheme("Light"));
    assert_eq!(cfg.error(), "");
    assert_eq!(cfg.color_scheme(), "light");
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("Theme=light"));
    assert_eq!(cfg.changes().color_scheme, 1);

    assert!(cfg.set_accent_color("#ABC"));
    assert_eq!(cfg.accent_color(), "#aabbcc");
    assert!(cfg.accent_overridden());
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("AccentColor=#aabbcc"));
    assert_eq!(cfg.changes().accent, 1);

    assert!(cfg.set_accent_color("#ff8800"));
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("AccentColor=#ff8800"));
    assert_eq!(cfg.accent_color(), "#ff8800");

    assert!(cfg.set_accent_color(""));
    assert!(!cfg.accent_overridden());
    assert_eq!(cfg.accent_color(), DEFAULT_ACCENT);
    let reloaded = Config::with_user_path(rc.clone());
    assert!(reloaded.get_user("Appearance", "AccentColor").is_none());

    assert!(cfg.set_color_scheme("dark"));
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("Theme=dark"));
    assert_eq!(cfg.color_scheme(), "dark");
}

#[test]
fn themeconfig_reload_picks_external_changes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    write_file(&d0.join("nord.json"), "{}");
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert_eq!(cfg.current_theme(), "rose");
    assert!(cfg.themes().iter().find(|t| t.name == "rose").unwrap().selected);

    write_file(&rc, "[Appearance]\nThemeFile=nord\nTheme=light\nAccentColor=#123456\n");
    cfg.reload();
    assert_eq!(cfg.current_theme(), "nord");
    assert_eq!(cfg.color_scheme(), "light");
    assert_eq!(cfg.accent_color(), "#123456");
    assert!(cfg.themes().iter().find(|t| t.name == "nord").unwrap().selected);

    write_file(&rc, "[Appearance]\nThemeFile=missing\n");
    cfg.reload();
    assert_eq!(cfg.current_theme(), "missing");
    assert!(cfg.themes().iter().all(|t| !t.selected));
}

#[test]
fn themeconfig_writes_missing_rc() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    let rc = root.join("nested/notihubrc");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert!(!rc.exists());
    assert!(cfg.set_theme("rose"));
    assert!(rc.exists());
    let text = fs::read_to_string(&rc).unwrap();
    assert!(text.contains("[Appearance]"));
    assert!(text.contains("ThemeFile=rose"));
    assert!(!text.contains("Theme="));
}

#[test]
fn themeconfig_invalid_setters_leave_rc_unchanged() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    write_file(&d0.join("dir.json"), "{}");
    fs::create_dir_all(d0.join("rose")).unwrap();
    let rc = root.join("notihubrc");
    let original = "[Other]\nKeep=yes\n\n[Appearance]\nThemeFile=rose\nTheme=light\nAccentColor=#abcdef\n";
    write_file(&rc, original);
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    let cases: Vec<(&str, &str)> = vec![
        ("theme", "does-not-exist"),
        ("theme", "../rose"),
        ("theme", "rose/other"),
        ("theme", "rose.json"),
        ("scheme", "solarized"),
        ("accent", "#12"),
        ("accent", "#1234567"),
        ("accent", "red"),
        ("accent", "#gggggg"),
        ("accent", "rgba(1, 2, 3, 0.5)"),
    ];
    for (kind, value) in cases {
        let ok = match kind {
            "theme" => cfg.set_theme(value),
            "scheme" => cfg.set_color_scheme(value),
            _ => cfg.set_accent_color(value),
        };
        assert!(!ok, "{kind} {value} should be rejected");
        assert!(!cfg.error().is_empty(), "{kind} {value} should set an error");
        assert_eq!(fs::read_to_string(&rc).unwrap(), original, "{kind} {value} modified rc");
        assert_eq!(cfg.current_theme(), "rose");
        assert_eq!(cfg.color_scheme(), "light");
        assert_eq!(cfg.accent_color(), "#abcdef");
    }
    assert_eq!(cfg.changes().current_theme, 0);
    assert_eq!(cfg.changes().themes, 0);
    assert_eq!(cfg.changes().color_scheme, 0);
    assert_eq!(cfg.changes().accent, 0);
}

#[test]
fn themeconfig_readonly_rc_rejects_setters() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), "{}");
    let rc = root.join("notihubrc");
    let original = "[Appearance]\nThemeFile=rose\nTheme=light\nAccentColor=#abcdef\n";
    write_file(&rc, original);
    set_mode(&rc, 0o444);
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    assert!(!cfg.set_theme("rose"));
    assert!(!cfg.set_theme(""));
    assert!(!cfg.set_color_scheme("dark"));
    assert!(!cfg.set_accent_color("#123456"));
    assert!(!cfg.set_accent_color(""));
    assert!(!cfg.error().is_empty());
    assert_eq!(cfg.current_theme(), "rose");
    assert_eq!(cfg.color_scheme(), "light");
    assert_eq!(cfg.accent_color(), "#abcdef");
    assert_eq!(cfg.changes(), Default::default());
    assert_eq!(fs::read_to_string(&rc).unwrap(), original);
    set_mode(&rc, 0o644);
}

// ---------------------------------------------------------------------------
// ThemeConfig: style fields
// ---------------------------------------------------------------------------

#[test]
fn themeconfig_builtin_theme_has_no_style_editor() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let rc = root.join("notihubrc");
    let original = "[Other]\nKeep=yes\n";
    write_file(&rc, original);
    let paths = appearance_paths(root, &[]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert_eq!(cfg.current_theme(), "");
    assert!(!cfg.style_editable());
    assert_eq!(cfg.style_path(), "");
    assert!(!cfg.style_message().is_empty());
    assert!(cfg.style_values().is_empty());

    assert!(!cfg.set_style_value("accent", "#123456"));
    assert!(!cfg.error().is_empty());
    assert_eq!(fs::read_to_string(&rc).unwrap(), original);
    assert_eq!(cfg.changes().style, 0);
}

#[test]
fn themeconfig_style_edit_persists_all_six_fields() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    let rose_path = d0.join("rose.json");
    let nord_path = d0.join("nord.json");
    write_file(&rose_path, r##"{"accent":"#123456","text.primary":"#eeeeee"}"##);
    write_file(&nord_path, r##"{"accent":"#654321"}"##);
    let rose_original = fs::read_to_string(&rose_path).unwrap();
    let nord_original = fs::read_to_string(&nord_path).unwrap();
    let rc = root.join("notihubrc");
    let rc_original = "[Appearance]\nThemeFile=rose\n";
    write_file(&rc, rc_original);
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    assert!(cfg.style_editable());
    assert_eq!(PathBuf::from(cfg.style_path()), rose_path);
    assert_eq!(cfg.style_message(), "");
    assert_eq!(cfg.style_value("accent"), Some("#123456"));
    assert_eq!(cfg.style_value("text.primary"), Some("#eeeeee"));
    assert_eq!(cfg.style_values().len(), 2);

    assert!(cfg.set_style_value("card.background", "#112233"));
    assert_eq!(cfg.error(), "");
    assert!(cfg.set_style_value("panel.background", "rgba(1, 2, 3, 0.5)"));
    assert!(cfg.set_style_value("radius.card", "24"));
    assert!(cfg.set_style_value("accent", "#abcdef"));
    assert_eq!(cfg.changes().style, 4);
    assert_eq!(cfg.style_value("card.background"), Some("#112233"));
    assert_eq!(cfg.style_value("panel.background"), Some("rgba(1, 2, 3, 0.5)"));
    assert_eq!(cfg.style_value("radius.card"), Some("24"));
    assert_eq!(cfg.style_value("accent"), Some("#abcdef"));
    assert_eq!(cfg.style_value("text.primary"), Some("#eeeeee"));
    // Only the documented keys are exposed; font keys are not theme styles.
    assert!(cfg.style_values().keys().all(|k| STYLE_SPECS.iter().any(|s| s.key == k)));

    let raw = fs::read_to_string(&rose_path).unwrap();
    let root_json: Value = serde_json::from_str(&raw).unwrap();
    let obj = root_json.as_object().unwrap();
    assert_eq!(obj.get("card.background").and_then(Value::as_str), Some("#112233"));
    assert_eq!(obj.get("panel.background").and_then(Value::as_str), Some("rgba(1, 2, 3, 0.5)"));
    assert_eq!(obj.get("accent").and_then(Value::as_str), Some("#abcdef"));
    assert_eq!(obj.get("radius.card").and_then(Value::as_f64), Some(24.0));
    assert_eq!(obj.get("text.primary").and_then(Value::as_str), Some("#eeeeee"));
    assert!(obj.get("card").is_none());

    // Re-reading sees the persisted values; other files stayed untouched.
    let reread = ThemeConfig::with_user_config(rc.clone(), appearance_paths(root, &[&d0]));
    assert_eq!(reread.style_value("accent"), Some("#abcdef"));
    assert_eq!(reread.style_value("radius.card"), Some("24"));
    assert_eq!(reread.style_value("card.background"), Some("#112233"));
    assert_eq!(fs::read_to_string(&nord_path).unwrap(), nord_original);
    assert_eq!(fs::read_to_string(&rc).unwrap(), rc_original);
    assert_ne!(raw, rose_original);
}

#[test]
fn themeconfig_style_edit_preserves_nested_structure() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    let rose_path = d0.join("rose.json");
    write_file(
        &rose_path,
        r##"{"card":{"background":"#010203","sheen":true},"accent":"#123456","custom":{"keep":1}}"##,
    );
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert_eq!(cfg.style_value("card.background"), Some("#010203"));

    assert!(cfg.set_style_value("card.background", "#112233"));
    let root_json: Value = serde_json::from_str(&fs::read_to_string(&rose_path).unwrap()).unwrap();
    let obj = root_json.as_object().unwrap();
    assert!(obj.get("card.background").is_none());
    let card = obj.get("card").unwrap().as_object().unwrap();
    assert_eq!(card.get("background").and_then(Value::as_str), Some("#112233"));
    assert_eq!(card.get("sheen").and_then(Value::as_bool), Some(true));
    assert_eq!(obj.get("accent").and_then(Value::as_str), Some("#123456"));
    assert_eq!(
        obj.get("custom").unwrap().get("keep").and_then(Value::as_i64),
        Some(1)
    );
    assert_eq!(cfg.style_value("card.background"), Some("#112233"));
}

#[test]
fn themeconfig_style_invalid_values_rejected() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    let rose_path = d0.join("rose.json");
    let original = r##"{"accent":"#123456","text.primary":"#eeeeee"}"##;
    write_file(&rose_path, original);
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);

    let cases: Vec<(&str, &str)> = vec![
        ("does.not.exist", "#123456"),
        ("accent", "red"),
        ("accent", "#12"),
        ("accent", "rgba(1, 2, 3, 4"),
        ("radius.card", "-1"),
        ("radius.card", "513"),
        ("radius.card", "wide"),
        ("font.size", "14"),
        ("font.family", "Sans"),
        ("card.background", "not-a-colour"),
        ("panel.background", "#12345"),
    ];
    for (key, value) in cases {
        assert!(!cfg.set_style_value(key, value), "{key}={value} should be rejected");
        assert!(!cfg.error().is_empty(), "{key}={value} should set an error");
        assert_eq!(fs::read_to_string(&rose_path).unwrap(), original, "{key}={value} changed the file");
        assert_eq!(cfg.style_value("accent"), Some("#123456"));
        assert_eq!(cfg.style_value("text.primary"), Some("#eeeeee"));
        assert_eq!(cfg.style_values().len(), 2);
    }
    assert_eq!(cfg.changes().style, 0);
    assert!(cfg.style_editable());
    assert_eq!(cfg.style_message(), "");
}

#[test]
fn themeconfig_style_missing_and_readonly_theme_file() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    fs::create_dir_all(&d0).unwrap();
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=missing\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc.clone(), paths);
    assert!(!cfg.style_editable());
    assert!(cfg.style_message().contains("not found"));
    assert!(!cfg.set_style_value("accent", "#123456"));
    assert!(!cfg.error().is_empty());
    assert!(!d0.join("missing.json").exists());

    // Read-only theme file: values are still visible, edits are rejected.
    let rose_path = d0.join("rose.json");
    let original = r##"{"accent":"#123456"}"##;
    write_file(&rose_path, original);
    set_mode(&rose_path, 0o444);
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    cfg.reload();
    assert!(!cfg.style_editable());
    assert!(cfg.style_message().contains("read-only"));
    assert_eq!(cfg.style_value("accent"), Some("#123456"));
    assert_eq!(PathBuf::from(cfg.style_path()), rose_path);
    assert!(!cfg.set_style_value("accent", "#abcdef"));
    assert!(!cfg.error().is_empty());
    assert_eq!(fs::read_to_string(&rose_path).unwrap(), original);
    assert_eq!(cfg.style_value("accent"), Some("#123456"));
    set_mode(&rose_path, 0o644);
}

#[test]
fn themeconfig_style_rejects_file_in_non_writable_directory() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    fs::create_dir_all(&d0).unwrap();
    let rose_path = d0.join("rose.json");
    let original = r##"{"accent":"#123456"}"##;
    write_file(&rose_path, original);
    // 0644 passes the old readonly-bit check, but the containing directory is
    // read-only, so the atomic save (temporary file in that directory) cannot
    // succeed; the theme must be reported as read-only up front.
    set_mode(&rose_path, 0o644);
    set_mode(&d0, 0o555);
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let paths = appearance_paths(root, &[&d0]);
    let mut cfg = ThemeConfig::with_user_config(rc, paths);
    assert!(!cfg.style_editable(), "message: {}", cfg.style_message());
    assert!(cfg.style_message().contains("read-only"), "{}", cfg.style_message());
    assert_eq!(cfg.style_value("accent"), Some("#123456"));
    assert!(!cfg.set_style_value("accent", "#abcdef"));
    assert!(cfg.error().contains("read-only"), "{}", cfg.error());
    assert_eq!(fs::read_to_string(&rose_path).unwrap(), original);
    set_mode(&d0, 0o755);
}

#[test]
fn themeconfig_themefile_cannot_escape_theme_directories() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    write_file(&d0.join("rose.json"), r##"{"accent":"#123456"}"##);
    let outside = root.join("outside").join("evil.json");
    write_file(&outside, r##"{"accent":"#654321"}"##);
    let rc = root.join("notihubrc");
    for value in [
        "../outside/evil".to_string(),
        "../outside/evil.json".to_string(),
        outside.to_string_lossy().to_string(),
        "sub/evil".to_string(),
    ] {
        write_file(&rc, &format!("[Appearance]\nThemeFile={value}\n"));
        let mut cfg = ThemeConfig::with_user_config(rc.clone(), appearance_paths(root, &[&d0]));
        assert_eq!(cfg.current_theme(), value);
        assert!(!cfg.style_editable(), "{value} must not be editable");
        assert!(cfg.style_path().is_empty(), "{value}");
        assert!(!cfg.set_style_value("accent", "#000000"), "{value}");
        assert!(!cfg.error().is_empty(), "{value}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), r##"{"accent":"#654321"}"##);
    }

    // A symlink inside the theme directory that resolves outside is rejected.
    std::os::unix::fs::symlink(&outside, d0.join("link.json")).unwrap();
    write_file(&rc, "[Appearance]\nThemeFile=link\n");
    let cfg = ThemeConfig::with_user_config(rc.clone(), appearance_paths(root, &[&d0]));
    assert!(!cfg.style_editable(), "symlink must not be editable");
    assert!(cfg.style_path().is_empty());

    // The absolute path of a real theme inside a search directory still works.
    write_file(&rc, &format!("[Appearance]\nThemeFile={}\n", d0.join("rose.json").display()));
    let cfg = ThemeConfig::with_user_config(rc, appearance_paths(root, &[&d0]));
    assert!(cfg.style_editable(), "message: {}", cfg.style_message());
    assert_eq!(PathBuf::from(cfg.style_path()), d0.join("rose.json"));
}

#[test]
fn themeconfig_style_edit_rechecks_directory_boundary_before_write() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let d0 = root.join("themes");
    let rose_path = d0.join("rose.json");
    write_file(&rose_path, r##"{"accent":"#123456"}"##);
    let rc = root.join("notihubrc");
    write_file(&rc, "[Appearance]\nThemeFile=rose\n");
    let mut cfg = ThemeConfig::with_user_config(rc, appearance_paths(root, &[&d0]));
    assert!(cfg.style_editable(), "message: {}", cfg.style_message());

    // Replace the previously validated theme file with a symlink escaping the
    // configured theme directories after the state was computed.
    let outside = root.join("outside").join("evil.json");
    let outside_content = r##"{"accent":"#654321"}"##;
    write_file(&outside, outside_content);
    fs::remove_file(&rose_path).unwrap();
    std::os::unix::fs::symlink(&outside, &rose_path).unwrap();

    assert!(!cfg.set_style_value("accent", "#abcdef"));
    assert!(cfg.error().contains("outside"), "error was {:?}", cfg.error());
    assert_eq!(fs::read_to_string(&outside).unwrap(), outside_content);
    assert_eq!(cfg.changes().style, 0);
}

// ---------------------------------------------------------------------------
// Font configuration
// ---------------------------------------------------------------------------

fn sample_installed() -> Vec<String> {
    vec!["A".to_string(), "B".to_string(), "C".to_string(), "Panel Main".to_string()]
}

#[test]
fn font_defaults_and_missing_file() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let cfg = FontConfig::new(&path);
    assert!(!cfg.error().unwrap_or("").is_empty());
    for settings in [cfg.panel(), cfg.popup()] {
        assert!(settings.shared);
        assert_eq!(settings.title_main, "");
        assert!(settings.title_fallbacks.is_empty());
        assert_eq!(settings.body_main, "");
        assert!(settings.body_fallbacks.is_empty());
        assert_eq!(settings.title_size, DEFAULT_TITLE_SIZE);
        assert_eq!(settings.title_weight, DEFAULT_TITLE_WEIGHT);
        assert_eq!(settings.title_spacing, DEFAULT_TITLE_SPACING);
        assert_eq!(settings.body_size, DEFAULT_BODY_SIZE);
        assert_eq!(settings.body_weight, DEFAULT_BODY_WEIGHT);
        assert_eq!(settings.body_spacing, DEFAULT_BODY_SPACING);
    }
    assert_eq!(cfg.panel().title_size, 20);
    assert_eq!(cfg.panel().title_weight, 700);
    assert_eq!(cfg.panel().title_spacing, 1.4);
    assert_eq!(cfg.panel().body_size, 14);
    assert_eq!(cfg.panel().body_weight, 400);
    assert_eq!(cfg.panel().body_spacing, 1.0);
    let installed = sample_installed();
    let title = cfg.font("panel", "title", 0, &installed, "Sans");
    assert_eq!(title.pixel_size, 20);
    assert_eq!(title.weight, 700);
    assert_eq!(title.families, vec!["Sans".to_string()]);
    assert!((title.letter_spacing - (1.4 - 1.0) * 0.1 * 20.0).abs() < 1e-9);
    let body = cfg.font("panel", "body", 0, &installed, "Sans");
    assert_eq!(body.pixel_size, 14);
    assert_eq!(body.weight, 400);
    assert!((body.letter_spacing - 0.0).abs() < 1e-9);
    let smaller = cfg.font("panel", "title", -2, &installed, "Sans");
    assert_eq!(smaller.pixel_size, 18);
    // Legacy region/role inputs.
    assert_eq!(FontRegion::parse("panel"), Some(FontRegion::Panel));
    assert_eq!(FontRegion::parse("bogus"), None);
    assert_eq!(FontRole::parse("title"), Some(FontRole::Title));
    assert_eq!(FontRole::parse("bogus"), None);
}

#[test]
fn font_corrupt_json_falls_back_to_defaults() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    write_file(&path, "{ not json");
    let cfg = FontConfig::new(&path);
    assert!(cfg.error().unwrap_or("").contains("not valid JSON"));
    assert_eq!(cfg.panel().title_size, 20);
    assert_eq!(cfg.panel().title_weight, 700);
    assert!(cfg.panel().shared);
    assert_eq!(cfg.popup().body_size, 14);

    write_file(&path, "[1, 2, 3]");
    let arr = FontConfig::new(&path);
    assert!(arr.error().unwrap_or("").contains("not valid JSON"));
    assert_eq!(arr.panel().body_size, 14);
}

#[test]
fn font_invalid_fields_reset_to_defaults() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    write_file(
        &path,
        r##"{"panel":{"shared":true,"titleSize":999,"titleWeight":600,"titleSpacing":3,"titleFallbacks":["A","A"]},"popup":"bad"}"##,
    );
    let mut cfg = FontConfig::new(&path);
    assert!(!cfg.error().unwrap_or("").is_empty());
    let panel = cfg.panel();
    assert_eq!(panel.title_size, 20);
    assert_eq!(panel.title_weight, 700);
    assert!((panel.title_spacing - 1.4).abs() < 1e-12);
    assert!(panel.title_fallbacks.is_empty());
    assert_eq!(panel.body_size, 14);
    assert_eq!(panel.body_weight, 400);
    assert!((panel.body_spacing - 1.0).abs() < 1e-12);
    assert!(panel.shared);
    assert_eq!(cfg.popup().body_size, 14);
    assert_eq!(cfg.popup().body_weight, 400);

    // Missing region uses defaults without an error; valid partial values load.
    write_file(&path, r##"{"panel":{"titleMain":"A","bodyMain":"X"}}"##);
    cfg.reload();
    assert_eq!(cfg.error().unwrap_or(""), "");
    assert_eq!(cfg.panel().title_main, "A");
    assert_eq!(cfg.panel().body_main, "A"); // shared true mirrors title
    assert_eq!(cfg.popup().title_size, 20);

    // Line breaks are rejected for family names; shared false keeps both roles.
    write_file(
        &path,
        r##"{"panel":{"shared":false,"titleMain":"A","bodyMain":"B","titleFallbacks":["C"],"bodyFallbacks":["D","E"]},"popup":{"shared":true,"titleMain":"P","bodyFallbacks":["Q"]}}"##,
    );
    cfg.reload();
    assert_eq!(cfg.error().unwrap_or(""), "");
    assert_eq!(cfg.panel().title_main, "A");
    assert_eq!(cfg.panel().body_main, "B");
    assert_eq!(cfg.panel().title_fallbacks, vec!["C".to_string()]);
    assert_eq!(cfg.panel().body_fallbacks, vec!["D".to_string(), "E".to_string()]);
    assert_eq!(cfg.popup().title_main, "P");
    assert_eq!(cfg.popup().body_main, "P");
    // shared=true mirrors the title list on load, so a stray body list is cleared.
    assert!(cfg.popup().body_fallbacks.is_empty());
}

#[test]
fn font_setters_persist_and_reload() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let mut cfg = FontConfig::new(&path);
    assert!(!cfg.error().unwrap_or("").is_empty());

    assert!(cfg.set_main_font("panel", "title", "Panel Main"));
    assert!(cfg.add_fallback_font("panel", "title", "Panel Fallback"));
    assert!(cfg.set_font_size("panel", "title", 20));
    assert!(cfg.set_font_weight("panel", "title", 400));
    assert!(cfg.set_letter_spacing("panel", "title", 1.5));
    assert!(cfg.set_font_size("panel", "body", 18));
    assert_eq!(cfg.error().unwrap_or(""), "");

    let panel = cfg.panel();
    assert_eq!(panel.title_main, "Panel Main");
    assert_eq!(panel.body_main, "Panel Main");
    assert_eq!(panel.title_fallbacks, vec!["Panel Fallback".to_string()]);
    assert_eq!(panel.body_fallbacks, vec!["Panel Fallback".to_string()]);
    assert_eq!(panel.title_weight, 400);
    assert!((panel.title_spacing - 1.5).abs() < 1e-12);
    assert_eq!(panel.body_size, 18);
    // Popup is untouched.
    assert_eq!(cfg.popup().title_main, "");
    assert!(cfg.popup().title_fallbacks.is_empty());
    assert_eq!(cfg.popup().title_size, 20);
    assert_eq!(cfg.popup().body_size, 14);

    assert!(path.exists());
    let mut reread = FontConfig::new(&path);
    assert_eq!(reread.error().unwrap_or(""), "");
    assert_eq!(reread.panel().title_main, "Panel Main");
    assert_eq!(reread.panel().body_main, "Panel Main");
    assert_eq!(reread.panel().title_fallbacks, vec!["Panel Fallback".to_string()]);
    assert_eq!(reread.panel().title_weight, 400);
    assert!((reread.panel().title_spacing - 1.5).abs() < 1e-12);
    assert_eq!(reread.panel().body_size, 18);
    assert_eq!(reread.popup().title_main, "");
    assert_eq!(reread.revision(), 1);

    let installed = sample_installed();
    let resolved = reread.font("panel", "title", 0, &installed, "Sans");
    assert_eq!(resolved.pixel_size, 20);
    assert_eq!(resolved.weight, 400);
    assert_eq!(resolved.families, vec!["Panel Main".to_string(), "Sans".to_string()]);
    assert!((resolved.letter_spacing - 1.0).abs() < 1e-9);
    let body = reread.font("panel", "body", 0, &installed, "Sans");
    assert_eq!(body.pixel_size, 18);
    // Shared family list: body resolves the title family list.
    assert_eq!(body.families, vec!["Panel Main".to_string(), "Sans".to_string()]);

    reread.reload();
    assert_eq!(reread.revision(), 2);
    assert_eq!(reread.error().unwrap_or(""), "");
}

#[test]
fn font_shared_toggle_keeps_body_copy_and_typography_separate() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let mut cfg = FontConfig::new(&path);

    assert!(cfg.set_main_font("panel", "title", "Main"));
    assert!(cfg.add_fallback_font("panel", "title", "F1"));
    assert_eq!(cfg.panel().body_main, "Main");
    assert_eq!(cfg.panel().body_fallbacks, vec!["F1".to_string()]);

    assert!(cfg.set_shared("panel", false));
    assert!(!cfg.panel().shared);
    assert_eq!(cfg.panel().body_main, "Main");
    assert_eq!(cfg.panel().body_fallbacks, vec!["F1".to_string()]);

    // Independent edits while unshared.
    assert!(cfg.set_main_font("panel", "title", "Title2"));
    assert!(cfg.set_main_font("panel", "body", "Body2"));
    assert_eq!(cfg.panel().title_main, "Title2");
    assert_eq!(cfg.panel().body_main, "Body2");
    assert!(cfg.add_fallback_font("panel", "body", "F2"));
    assert_eq!(cfg.panel().title_fallbacks, vec!["F1".to_string()]);
    assert_eq!(cfg.panel().body_fallbacks, vec!["F1".to_string(), "F2".to_string()]);

    // Typography is always separate.
    assert!(cfg.set_font_size("panel", "title", 30));
    assert!(cfg.set_font_size("panel", "body", 16));
    assert_eq!(cfg.panel().title_size, 30);
    assert_eq!(cfg.panel().body_size, 16);

    assert!(cfg.set_shared("panel", true));
    assert!(cfg.panel().shared);
    assert_eq!(cfg.panel().body_main, "Title2");
    assert_eq!(cfg.panel().body_fallbacks, vec!["F1".to_string()]);
    assert_eq!(cfg.panel().title_size, 30);
    assert_eq!(cfg.panel().body_size, 16);
    assert_eq!(cfg.popup().title_main, "");
    assert_eq!(cfg.popup().title_size, 20);

    let reread = FontConfig::new(&path);
    assert_eq!(reread.error().unwrap_or(""), "");
    assert!(reread.panel().shared);
    assert_eq!(reread.panel().body_main, "Title2");
    assert_eq!(reread.panel().title_size, 30);
    assert_eq!(reread.panel().body_size, 16);
}

#[test]
fn font_fallback_ordering_and_validation() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let mut cfg = FontConfig::new(&path);

    // Popup is shared by default: body edits go to the shared title list.
    assert!(cfg.add_fallback_font("popup", "body", "First"));
    assert!(cfg.add_fallback_font("popup", "body", "Second"));
    assert!(cfg.add_fallback_font("popup", "body", "Third"));
    assert_eq!(
        cfg.popup().title_fallbacks,
        vec!["First".to_string(), "Second".to_string(), "Third".to_string()]
    );
    assert_eq!(cfg.popup().body_fallbacks, cfg.popup().title_fallbacks);

    let bytes = fs::read(&path).unwrap();
    let revision = cfg.revision();
    assert!(!cfg.add_fallback_font("popup", "body", "First"));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.add_fallback_font("popup", "body", ""));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.add_fallback_font("popup", "body", "Bad\nName"));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.remove_fallback_font("popup", "body", 3));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.remove_fallback_font("popup", "body", -1));
    assert!(!cfg.move_fallback_font("popup", "body", 0, 9));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.move_fallback_font("popup", "body", 2, -1));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(cfg.revision(), revision);

    assert!(cfg.move_fallback_font("popup", "body", 2, 0));
    assert_eq!(cfg.error().unwrap_or(""), "");
    assert_eq!(
        cfg.popup().title_fallbacks,
        vec!["Third".to_string(), "First".to_string(), "Second".to_string()]
    );
    assert!(cfg.remove_fallback_font("popup", "body", 1));
    assert_eq!(
        cfg.popup().title_fallbacks,
        vec!["Third".to_string(), "Second".to_string()]
    );

    // No-op move clears the error and succeeds without writing.
    assert!(!cfg.remove_fallback_font("popup", "body", 7));
    assert!(!cfg.error().unwrap_or("").is_empty());
    let bytes = fs::read(&path).unwrap();
    let revision = cfg.revision();
    assert!(cfg.move_fallback_font("popup", "body", 0, 0));
    assert_eq!(cfg.error().unwrap_or(""), "");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(cfg.revision(), revision);
}

#[test]
fn font_invalid_setters_do_not_write_or_bump_revision() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let mut cfg = FontConfig::new(&path);
    assert!(cfg.set_main_font("panel", "title", "Main"));
    let bytes = fs::read(&path).unwrap();
    let revision = cfg.revision();
    let changes_before = cfg.clone();

    assert!(!cfg.set_font_size("panel", "title", 9));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.set_font_size("panel", "title", 65));
    assert!(!cfg.set_font_weight("panel", "title", 600));
    assert!(!cfg.set_font_weight("panel", "title", 100));
    assert!(!cfg.set_letter_spacing("panel", "title", -0.6));
    assert!(!cfg.set_letter_spacing("panel", "title", 2.1));
    assert!(!cfg.set_font_size("bogus", "title", 20));
    assert!(!cfg.error().unwrap_or("").is_empty());
    assert!(!cfg.set_font_size("panel", "bogus", 20));
    assert!(!cfg.set_main_font("panel", "title", "Line\nBreak"));
    assert!(!cfg.set_shared("bogus", false));

    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(cfg.revision(), revision);
    assert_eq!(cfg.panel().title_size, changes_before.panel().title_size);
    assert_eq!(cfg.panel().title_weight, changes_before.panel().title_weight);
    assert!((cfg.panel().title_spacing - changes_before.panel().title_spacing).abs() < 1e-12);
    assert_eq!(cfg.panel().title_main, "Main");

    // Boundaries are accepted.
    assert!(cfg.set_font_size("panel", "title", 10));
    assert!(cfg.set_font_size("panel", "title", 64));
    for weight in [200, 300, 400, 500, 700, 900] {
        assert!(cfg.set_font_weight("panel", "title", weight));
    }
    assert!(cfg.set_letter_spacing("panel", "title", -0.5));
    assert!(cfg.set_letter_spacing("panel", "title", 2.0));
}

#[test]
fn font_resolution_uses_installed_and_system_fonts() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    let mut cfg = FontConfig::new(&path);
    assert!(cfg.set_shared("popup", false));
    // Unavailable main is skipped; available fallbacks keep their order.
    assert!(cfg.set_main_font("popup", "body", "Missing"));
    assert!(cfg.add_fallback_font("popup", "body", "B"));
    assert!(cfg.add_fallback_font("popup", "body", "Missing2"));
    assert!(cfg.add_fallback_font("popup", "body", "C"));
    let installed = vec!["A".to_string(), "B".to_string(), "C".to_string()];
    let families = cfg.family_list("popup", "body", &installed, "Sys");
    assert_eq!(families, vec!["B".to_string(), "C".to_string(), "Sys".to_string()]);
    let resolved = cfg.font("popup", "body", 0, &installed, "Sys");
    assert_eq!(resolved.families, families);

    // Moving a fallback changes the resolution order.
    assert!(cfg.move_fallback_font("popup", "body", 2, 0));
    let families = cfg.family_list("popup", "body", &installed, "Sys");
    assert_eq!(families, vec!["C".to_string(), "B".to_string(), "Sys".to_string()]);
    assert_eq!(cfg.font("popup", "body", 0, &installed, "Sys").families, families);

    // Available main comes first; system font already present is not duplicated.
    assert!(cfg.set_main_font("popup", "body", "A"));
    let families = cfg.family_list("popup", "body", &installed, "Sys");
    assert_eq!(families, vec!["A".to_string(), "C".to_string(), "B".to_string(), "Sys".to_string()]);
    let dedup = cfg.family_list("popup", "body", &installed, "B");
    assert_eq!(dedup.iter().filter(|f| f.as_str() == "B").count(), 1);
    assert_eq!(dedup[0], "A");
    let only_system = cfg.family_list("popup", "body", &[], "Sys");
    assert_eq!(only_system, vec!["Sys".to_string()]);
    let no_system = cfg.family_list("popup", "body", &installed, "");
    assert_eq!(no_system, vec!["A".to_string(), "C".to_string(), "B".to_string()]);

    // Availability check and unknown region fallback.
    assert!(!family_available("", &installed));
    assert!(family_available("A", &installed));
    assert!(!family_available("Z", &installed));
    assert!(!cfg.family_available("", &installed));
    assert_eq!(cfg.font("bogus", "title", 0, &installed, "Sys").pixel_size, 20);
    assert_eq!(cfg.region("bogus"), None);
    assert_eq!(cfg.region_settings(FontRegion::Panel).title_size, 20);
}

#[test]
fn font_preserves_unknown_fields_on_write() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("fonts.json");
    write_file(
        &path,
        r##"{"version":1,"theme":"keep-me","panel":{"titleMain":"A","customKey":42,"nested":{"x":1}},"popup":{"titleSize":22,"extra":true},"topExtra":[1,2]}"##,
    );
    let mut cfg = FontConfig::new(&path);
    assert_eq!(cfg.error().unwrap_or(""), "");
    assert_eq!(cfg.panel().title_main, "A");
    assert!(cfg.set_font_size("panel", "title", 24));

    let root: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let obj = root.as_object().unwrap();
    assert_eq!(obj.get("theme").and_then(Value::as_str), Some("keep-me"));
    assert_eq!(obj.get("version").and_then(Value::as_i64), Some(1));
    assert_eq!(obj.get("topExtra").and_then(Value::as_array).map(|a| a.len()), Some(2));
    let panel = obj.get("panel").unwrap().as_object().unwrap();
    assert_eq!(panel.get("customKey").and_then(Value::as_i64), Some(42));
    assert_eq!(panel.get("nested").unwrap().get("x").and_then(Value::as_i64), Some(1));
    assert_eq!(panel.get("titleSize").and_then(Value::as_i64), Some(24));
    let popup = obj.get("popup").unwrap().as_object().unwrap();
    assert_eq!(popup.get("extra").and_then(Value::as_bool), Some(true));
    assert_eq!(popup.get("titleSize").and_then(Value::as_i64), Some(22));
}

// ---------------------------------------------------------------------------
// Product paths
// ---------------------------------------------------------------------------

#[test]
fn user_paths_use_notihub_name() {
    let fonts = paths::user_fonts_file();
    assert!(fonts.ends_with("notihub/fonts.json"), "{}", fonts.display());
    let themes = paths::user_themes_dir();
    assert!(themes.ends_with("notihub/themes"), "{}", themes.display());
    let rc = paths::user_config_file();
    assert_eq!(rc.file_name().and_then(|n| n.to_str()), Some("notihubrc"));
    for dir in paths::theme_search_paths() {
        let text = dir.to_string_lossy();
        assert!(!text.contains("glassosd"), "unexpected legacy path {}", text);
        assert!(text.contains("notihub/themes"), "unexpected theme dir {}", text);
    }
}
