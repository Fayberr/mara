//! Documents as PDF files: what they say, where they break and what they look like.

mod fields;
mod looks;
mod reader;

use mara_ui::pdf::{self, Document, Error, Flow, Paper, break_before, keep, link, with_next};
use mara_ui::prelude::*;
use reader::Reader;

fn font(name: &str) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/test-fonts/");
    std::fs::read(format!("{folder}{name}")).expect("test font")
}

fn fonts() -> UiConfig {
    UiConfig {
        fonts: [
            "Inter-Regular.ttf",
            "NotoSansArabic-Regular.ttf",
            "NotoSansHebrew-Regular.ttf",
            "JetBrainsMono-Regular.ttf",
            "NotoColorEmoji-COLRv1.ttf",
        ]
        .map(font)
        .to_vec(),
        system_fonts: false,
        ..UiConfig::default()
    }
}

fn paper(width: f32, height: f32) -> Document {
    Document::new(Paper::new(width, height))
        .margins(0.0)
        .ui(fonts())
}

fn read(document: &Document, content: impl FnOnce(&mut Flow<'_>) -> Result<(), Error>) -> Reader {
    let mut file = Vec::new();
    document.write(&mut file, content).expect("document");
    Reader::new(&file)
}

fn bar(height: f32) -> Element {
    row().height(height).bg(Color::hex(0x336699))
}

/// The texts of all pages without the ends of runs.
fn texts(reader: &Reader) -> Vec<String> {
    (0..reader.pages().len())
        .map(|n| {
            reader
                .text(n)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn text_reads_as_it_was_written() {
    let reader = read(&paper(600.0, 600.0), |flow| {
        flow.add(text("Plain, office & fjord: “quoted” €5"))?;
        // Left to right on the page, so the letters come from the last to the first.
        flow.add(text("שלום"))?;
        flow.add(text("سلام"))?;
        flow.add(text("x\u{301}q\u{308}"))?;
        flow.add(text("a -> b != c").font_family("JetBrains Mono"))?;
        flow.add(text("ok 👍🏽 ❤\u{fe0f} 👨\u{200d}👩\u{200d}👧"))?;
        flow.add(text("small").text_case(TextCase::Uppercase))?;
        flow.add(
            text("cut here because it does not fit")
                .width(60.0)
                .max_lines(1)
                .ellipsis(true),
        )?;
        flow.add(rich_text([
            span("one "),
            span("two").color(Color::hex(0xff0000)),
        ]))
    });
    let found = reader.text(0);
    let lines: Vec<&str> = found.lines().filter(|l| !l.trim().is_empty()).collect();
    let joined = lines.join("");
    for wanted in [
        "Plain, office & fjord: “quoted” €5",
        "םולש",
        "x\u{301}q\u{308}",
        "a -> b != c",
        "👍🏽",
        "❤\u{fe0f}",
        "👨\u{200d}👩\u{200d}👧",
        "SMALL",
        "…",
        "one two",
    ] {
        assert!(joined.contains(wanted), "{wanted:?} in {lines:#?}");
    }
    assert!(joined.contains("م\u{627}\u{644}س"), "{lines:#?}");
    assert!(!joined.contains('\u{FFFD}'), "{lines:#?}");
}

#[test]
fn title_language_and_links_are_in_the_file() {
    let document = paper(200.0, 100.0)
        .title("Größe (1)")
        .author("A")
        .language("de-CH")
        .link_targets(|id| (id == 7).then(|| "https://example.com/seven".into()));
    let reader = read(&document, |flow| {
        flow.add(link("https://example.com/a(b)", text("there")))?;
        flow.add(rich_text([
            span("go "),
            span("on").link(7),
            span(" no").link(8),
        ]))?;
        flow.add(link("https://example.com/long", bar(150.0)))
    });
    assert!(reader.catalog().contains("/Lang(de-CH)"));
    assert!(reader.info().contains("/Title<FEFF004700720"));
    let links: Vec<&str> = reader.bodies().filter(|b| b.contains("/Annot")).collect();
    let to = |address: &str| links.iter().filter(|b| b.contains(address)).count();
    assert_eq!(to("(https://example.com/a\\(b\\))"), 1);
    assert_eq!(to("/seven)"), 1);
    // Cut in two, or as often as pages are needed.
    assert_eq!(to("/long)"), 2);
}

#[test]
fn the_same_content_gives_the_same_bytes() {
    let write = || {
        let mut file = Vec::new();
        paper(300.0, 200.0)
            .footer(|page| text(format!("{}/{}", page.number, page.count)))
            .write(&mut file, |flow| {
                for n in 0..30 {
                    flow.add(text(format!("Line {n} ❤ سلام")))?;
                }
                flow.add(
                    bar(50.0)
                        .radius(9.0)
                        .shadow(Shadow::new(0.0, 2.0, 9.0, Color::BLACK)),
                )?;
                flow.add(bar(50.0).bg(conic_gradient(0.0, [Color::BLACK, Color::WHITE])))
            })
            .expect("document");
        file
    };
    assert!(write() == write());
}

#[test]
fn headings_of_tables_repeat_and_rows_stay_whole() {
    let reader = read(&paper(200.0, 100.0), |flow| {
        flow.add(bar(70.0))?;
        flow.heading(text("Title").height(15.0))?;
        flow.table(
            || text("Head").height(15.0),
            (0..9).map(|n| {
                column()
                    .height(25.0)
                    .child(format!("a{n}"))
                    .child(format!("b{n}"))
            }),
        )
    });
    assert_eq!(
        texts(&reader),
        [
            "",
            "Title Head a0 b0 a1 b1",
            "Head a2 b2 a3 b3 a4 b4",
            "Head a5 b5 a6 b6 a7 b7",
            "Head a8 b8"
        ]
    );
}

#[test]
fn breaks_go_where_they_are_asked_for() {
    let line = |name: &'static str| text(name).height(20.0);
    type Line = fn(&'static str) -> Element;
    type Content = fn(&mut Flow<'_>, Line) -> Result<(), Error>;
    let pages = |content: Content| texts(&read(&paper(200.0, 100.0), |flow| content(flow, line)));
    // One block that is cut between its children.
    assert_eq!(
        pages(|flow, line| flow.add(
            column()
                .child(bar(50.0))
                .child(line("a"))
                .child(line("b"))
                .child(line("c"))
        )),
        ["a b", "c"]
    );
    assert_eq!(
        pages(|flow, line| {
            flow.add(column().child(bar(50.0)).child(keep(
                column().child(line("a")).child(line("b")).child(line("c")),
            )))
        }),
        ["", "a b c"]
    );
    assert_eq!(
        pages(|flow, line| {
            flow.add(column().child(line("a")).child(break_before(line("b"))))?;
            flow.page_break()?;
            flow.page_break()?;
            flow.add(line("c"))
        }),
        ["a", "b", "c"]
    );
    assert_eq!(
        pages(|flow, line| {
            flow.add(
                column()
                    .child(bar(70.0))
                    .child(with_next(line("title")))
                    .child(line("first"))
                    .child(line("second")),
            )
        }),
        ["", "title first second"]
    );
    // Higher than a page, so it cannot be kept.
    assert_eq!(pages(|flow, _| flow.add(keep(bar(250.0)))).len(), 3);
}

#[test]
fn long_text_goes_on_line_by_line() {
    let words: Vec<String> = (0..600).map(|n| format!("w{n}")).collect();
    let all = words.join(" ");
    let document = paper(200.0, 150.0).footer(|page| text(format!("[{}]", page.number)));
    let reader = read(&document, |flow| flow.add(text(all.clone())));
    let pages = texts(&reader);
    assert!(pages.len() > 10, "{}", pages.len());
    let mut found = String::new();
    for (n, page) in pages.iter().enumerate() {
        let (words, number) = page.split_once('[').expect("footer");
        assert_eq!(number, format!("{}]", n + 1));
        found.push_str(words);
    }
    assert_eq!(found.trim(), all);
}

#[test]
fn headers_know_the_number_of_pages_and_take_room() {
    let document = paper(200.0, 100.0)
        .header(|page| text(format!("{} of {}", page.number, page.count)).height(20.0))
        .footer(|_| bar(20.0));
    let reader = read(&document, |flow| {
        flow.add(bar(60.0))?;
        flow.add(bar(60.0))
    });
    assert_eq!(texts(&reader), ["1 of 2", "2 of 2"]);
}

#[test]
fn a_font_that_forbids_it_is_not_embedded_but_its_text_is_found() {
    let data = font("Inter-Regular.ttf");
    let at = data.windows(4).position(|w| w == b"OS/2").expect("table");
    let offset = u32::from_be_bytes(data[at + 8..at + 12].try_into().expect("offset")) as usize;
    let size = |kind: [u8; 2]| {
        let mut data = data.clone();
        data[offset + 8..offset + 10].copy_from_slice(&kind);
        let document = paper(200.0, 60.0).ui(UiConfig {
            fonts: vec![data],
            system_fonts: false,
            ..UiConfig::default()
        });
        let reader = read(&document, |flow| flow.add(text("Secret")));
        assert_eq!(texts(&reader), ["Secret"]);
        let curves = reader.code(0).matches(" c\n").count();
        let program = reader.streams().find(|(b, _)| b.contains("CIDFontType0C"));
        (curves, program.expect("font program").1.len())
    };
    let (curves, program) = size([0, 0]);
    assert_eq!(curves, 0);
    // Restricted, whole or nothing, bitmaps only.
    for kind in [[0, 2], [1, 0], [2, 0]] {
        let (shapes, blank) = size(kind);
        assert!(
            shapes > 20 && blank + 100 < program,
            "{shapes} {blank} {program}"
        );
    }
    // Preview and print, and restricted together with something more generous.
    for kind in [[0, 4], [0, 8], [0, 10]] {
        assert_eq!(size(kind), (0, program));
    }
}

#[test]
fn a_jpeg_file_stays_as_it_is_and_an_image_is_stored_once() {
    let picture = Image::from_straight_rgba8(30, 20, &[200; 2400]).expect("image");
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 20, 0, 30, 3];
    jpeg.extend([0; 40]);
    let pictures = |file: Option<Vec<u8>>| {
        let reader = read(&paper(200.0, 200.0), |flow| {
            if let Some(file) = file {
                flow.original(&picture, file);
            }
            flow.add(image(picture.clone()).size(50.0))?;
            flow.add(image(picture.clone()).size(50.0))
        });
        let images = reader
            .streams()
            .filter(|(b, _)| b.contains("/Subtype/Image"));
        images
            .map(|(b, s)| (b.contains("/DCTDecode"), s.to_vec()))
            .collect::<Vec<_>>()
    };
    assert_eq!(pictures(Some(jpeg.clone())), [(true, jpeg.clone())]);
    // Another size, or no such file at all.
    jpeg[8] = 21;
    for other in [None, Some(jpeg), Some(b"GIF89a".to_vec())] {
        let found = pictures(other);
        // The alpha is a picture of its own.
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|(jpeg, _)| !jpeg));
    }
}

#[test]
fn hostile_sizes_and_empty_documents_are_errors() {
    let write = |document: Document, element: fn() -> Element| {
        document.write(Vec::new(), |flow| flow.add(element()))
    };
    let small = || bar(10.0);
    for (w, h) in [
        (0.0, 10.0),
        (-5.0, 100.0),
        (f32::NAN, 100.0),
        (100.0, f32::INFINITY),
        (1e9, 1e9),
    ] {
        assert!(
            matches!(write(paper(w, h), small), Err(Error::Paper)),
            "{w} {h}"
        );
    }
    for margins in [60.0, -1.0, f32::NAN] {
        let document = paper(100.0, 100.0).margins(margins);
        assert!(
            matches!(write(document, small), Err(Error::Paper)),
            "{margins}"
        );
    }
    let crowded = paper(100.0, 100.0).header(|_| bar(95.0));
    assert!(matches!(
        write(crowded, small),
        Err(Error::NoRoom { page: 1 })
    ));
    let growing = paper(100.0, 100.0).header(|page| bar(if page.count == 1 { 30.0 } else { 10.0 }));
    assert!(matches!(
        write(growing, small),
        Err(Error::NoRoom { page: 1 })
    ));
    let table = paper(100.0, 100.0).write(Vec::new(), |flow| {
        flow.table(|| bar(95.0), (0..9).map(|_| bar(40.0)))
    });
    assert!(matches!(table, Err(Error::NoRoom { .. })), "{table:?}");

    let empty = paper(100.0, 100.0).write(Vec::new(), |_| Ok(()));
    assert!(matches!(empty, Err(Error::Empty)));
    let only_break = paper(100.0, 100.0).write(Vec::new(), |flow| flow.page_break());
    assert!(matches!(only_break, Err(Error::Empty)));
    let huge = write(paper(100.0, 100.0), || bar(1e12));
    assert!(matches!(huge, Err(Error::TooLarge)), "{huge:?}");
}

#[test]
fn errors_of_the_output_and_of_the_app_come_back() {
    struct Full;
    impl std::io::Write for Full {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let result = paper(100.0, 100.0).write(Full, |flow| flow.add(bar(10.0)));
    assert!(matches!(result, Err(Error::Io(_))));
    let result = paper(100.0, 100.0).write(Vec::new(), |_| {
        std::fs::read("/no/such/file")?;
        Ok(())
    });
    assert!(matches!(result, Err(Error::Io(_))));
}

#[test]
fn numbers_that_are_none_do_not_break_the_file() {
    let reader = read(&paper(200.0, 200.0), |flow| {
        flow.add(
            canvas(|p, _| {
                let mut path = Path::new();
                path.move_to(Point::new(f32::NAN, 1.0))
                    .line_to(Point::new(f32::INFINITY, -1e30));
                p.fill_path(path.clone(), Color::BLACK);
                let mut stroke = Stroke::new(1e20);
                stroke.dashes = [f32::NAN, -1.0].into();
                p.stroke(path, stroke, Color::BLACK);
            })
            .size(50.0),
        )?;
        flow.add(bar(20.0).radius(f32::INFINITY).shadow(Shadow::new(
            f32::NAN,
            0.0,
            1e9,
            Color::BLACK,
        )))
    });
    assert_eq!(reader.pages().len(), 1);
    for word in ["NaN", "inf", "e+", "E+"] {
        assert!(!reader.code(0).contains(word), "{word}");
    }
}

#[test]
fn helpers_change_nothing_outside_a_document() {
    let ui = Ui::new(
        |_| {
            column()
                .child(pdf::link("x", text("a")))
                .child(pdf::keep(text("b")))
        },
        UiConfig::default(),
    );
    assert!(ui.find_text("a").is_some() && ui.find_text("b").is_some());
}

#[test]
fn a_running_app_can_write_a_document() {
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = done.clone();
    let mut app = mara_testing::TestApp::builder()
        .size(100.0, 100.0)
        .build(move |cx| {
            let count = cx.signal(0);
            row().size(50.0).test_id("save").on_click(move || {
                count.set(3);
                let reader = read(&paper(200.0, 100.0), |flow| {
                    flow.add(text_rx(move || format!("{} things", count.get())))?;
                    flow.add(dynamic(move |_| text(format!("{} more", count.get()))))
                });
                assert_eq!(texts(&reader), ["3 things 3 more"]);
                told.set(true);
            })
        });
    app.click(mara_testing::test_id("save"));
    assert!(done.get());
}
