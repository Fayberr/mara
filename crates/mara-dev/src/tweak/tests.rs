use super::*;
use crate::testutil::TempDir;

fn texts(source: &str) -> Vec<&str> {
    find(source)
        .iter()
        .map(|f| &source[f.start..f.end])
        .collect()
}

#[test]
fn finds_literals_of_every_kind() {
    let source = r##"
        let a = tweak!(12.0);
        let b = tweak!(-4);
        let c = tweak!(0x25_63_eb);
        let d = tweak!(true);
        let e = tweak!("say \"hi\"");
        let f = tweak!(r#"raw "text""#);
        let g = mara::tweak!(1.5e-3_f32);
        let h = tweak![7u64];
        let i = tweak!(Color::hex(0xff8800));
    "##;
    assert_eq!(
        texts(source),
        [
            "12.0",
            "-4",
            "0x25_63_eb",
            "true",
            r#""say \"hi\"""#,
            r##"r#"raw "text""#"##,
            "1.5e-3_f32",
            "7u64",
            "0xff8800",
        ]
    );
}

#[test]
fn comments_strings_lifetimes_and_other_names_are_not_mistaken() {
    let source = r##"
        // tweak!(1)
        /* tweak!(2) /* nested tweak!(3) */ tweak!(4) */
        let s = "tweak!(5)";
        let r = r#"tweak!(6)"#;
        let q = '"'; let n = '\'';
        fn f<'a>(x: &'a str) -> &'a str { x }
        let t = tweak!(7);
        untweak!(8); tweaker!(9); tweak(10); tweak!(x); tweak!(1 + 2);
        for i in 0..tweak!(11) {}
    "##;
    assert_eq!(texts(source), ["7", "11"]);
}

#[test]
fn places_match_the_compiler() {
    // Verified against `line!()` and `column!()`: columns count characters and a
    // call starts at the first segment of its path.
    let source =
        "fn main() {\n    let u = \"ü\"; let z = tweak!(10);\n    let p = m::tweak!(9);\n}\n";
    let places: Vec<_> = find(source).iter().map(|f| (f.line, f.column)).collect();
    assert_eq!(places, [(2, 26), (3, 13)]);
    let multiline = "let s = \"a\nb\"; tweak!(1);\n/* x\n */ tweak!(2)";
    let places: Vec<_> = find(multiline).iter().map(|f| (f.line, f.column)).collect();
    assert_eq!(places, [(2, 5), (4, 5)]);
}

#[test]
fn values_parse_by_type() {
    let mut f = 0.0f32;
    assert!(parse_into("12", &mut f) && f == 12.0);
    assert!(parse_into("-4.5_f32", &mut f) && f == -4.5);
    let mut n = 0u32;
    assert!(parse_into("0x25_63_eb", &mut n) && n == 0x2563eb);
    assert!(parse_into("7u32", &mut n) && n == 7);
    assert!(!parse_into("-1", &mut n) && n == 7, "out of range stays");
    assert!(!parse_into("1.5", &mut n) && n == 7);
    let mut hex = 0i64;
    assert!(parse_into("0xf32", &mut hex) && hex == 0xf32);
    let mut b = false;
    assert!(parse_into("true", &mut b) && b);
    let mut s = "";
    assert!(parse_into(r#""a\tb\u{e9}\x41\"""#, &mut s));
    assert_eq!(s, "a\tbéA\"");
    assert!(parse_into("\"one \\\n      two\"", &mut s) && s == "one two");
    assert!(parse_into(r##"r#"a\n"#"##, &mut s) && s == r"a\n");
    let mut unsupported = 'x';
    assert!(!parse_into("\"y\"", &mut unsupported));
}

#[test]
fn reload_follows_edits_and_ignores_restructuring() {
    let dir = TempDir::new("tweak");
    let path = dir.path().join("view.rs");
    let write = |source: &str| std::fs::write(&path, source).unwrap();
    write("(tweak!(1), tweak!(2))");
    let mut sources = Sources::default();
    assert_eq!(sources.literal(&path, 1, 2), Some("1"));
    assert_eq!(sources.literal(&path, 1, 13), Some("2"));
    assert_eq!(sources.literal(&path, 1, 3), None);
    assert!(sources.reload().is_empty());

    // The first value grows, which moves the second: both still resolve.
    write("(tweak!(1000), tweak!(2))");
    assert_eq!(
        sources.reload(),
        [Changed {
            path: path.clone(),
            place: (1, 2)
        }]
    );
    assert_eq!(sources.literal(&path, 1, 2), Some("1000"));
    assert_eq!(sources.literal(&path, 1, 13), Some("2"));

    // A tweak was added: keep the old values until the program is rebuilt.
    write("(tweak!(5), tweak!(1000), tweak!(2))");
    assert!(sources.reload().is_empty());
    assert_eq!(sources.literal(&path, 1, 2), Some("1000"));
}

#[test]
fn source_paths_are_found_above_the_manifest() {
    let dir = TempDir::new("tweak-path");
    let manifest = dir.path().join("crates/app");
    std::fs::create_dir_all(manifest.join("src")).unwrap();
    std::fs::write(manifest.join("src/main.rs"), "").unwrap();
    let manifest_dir = manifest.to_str().unwrap();
    assert_eq!(
        source_path(manifest_dir, "crates/app/src/main.rs"),
        manifest.join("src/main.rs")
    );
}
