use super::*;

#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: u32,
    title: String,
    tags: Vec<SharedStr>,
    due: Option<(i32, f32)>,
}
crate::keep_struct!(Item {
    id,
    title,
    tags,
    due
});

fn round<T: Keep + PartialEq + std::fmt::Debug>(value: T) {
    let text = encode(&value);
    assert_eq!(decode::<T>(&text).as_ref(), Some(&value), "{text}");
}

#[test]
fn values_come_back_as_they_were() {
    round(0u8);
    round(i64::MIN);
    round(-1.5f32);
    round(f64::INFINITY);
    round(true);
    round('"');
    round('é');
    round(String::new());
    round("a \"quoted\" \\ string,\n)]}:\t".to_string());
    round(Some(-3));
    round(None::<i32>);
    round(Some(None::<f32>));
    round(None::<Option<String>>);
    round(Vec::<u8>::new());
    round(vec![vec!["x".to_string()], vec![]]);
    round((1,));
    round((1, "two".to_string(), false, 'c', 5.0, vec![(6, 7)]));
    round(vec![
        Item {
            id: 7,
            title: "Water, {plants}".into(),
            tags: vec!["home".into()],
            due: Some((3, 0.5)),
        },
        Item {
            id: 8,
            title: String::new(),
            tags: vec![],
            due: None,
        },
    ]);
}

#[test]
fn a_changed_type_is_noticed() {
    assert_eq!(decode::<i32>(&encode(&"12".to_string())), None);
    assert_eq!(decode::<String>(&encode(&12)), None);
    assert_eq!(decode::<i32>(&encode(&1.5)), None);
    assert_eq!(decode::<bool>(&encode(&1)), None);
    assert_eq!(decode::<Option<i32>>(&encode(&3)), None);
    assert_eq!(decode::<Option<i32>>(&encode(&-3)), None);
    assert_eq!(decode::<i32>(&encode(&Some(3))), None);
    assert_eq!(decode::<Vec<i32>>(&encode(&(1, 2))), None);
    assert_eq!(decode::<(i32, i32)>(&encode(&(1, 2, 3))), None);
    // Widening a number loses nothing, so it carries over.
    assert_eq!(decode::<f64>(&encode(&3u8)), Some(3.0));
}

#[test]
fn a_changed_struct_is_noticed() {
    #[derive(Debug, PartialEq)]
    struct Older {
        id: u32,
    }
    crate::keep_struct!(Older { id });
    let item = Item {
        id: 1,
        title: "t".into(),
        tags: vec![],
        due: None,
    };
    assert_eq!(decode::<Older>(&encode(&item)), None, "extra fields");
    assert_eq!(
        decode::<Item>(&encode(&Older { id: 1 })),
        None,
        "missing fields"
    );
    assert_eq!(decode::<Older>("{id:4}"), Some(Older { id: 4 }));
}

#[test]
fn damaged_text_is_refused_without_panicking() {
    for text in ["", "[", "[1,", "\"abc", "(1", "{id:}", "{id:1", "1x", "+"] {
        assert_eq!(decode::<Vec<i32>>(text), None, "{text:?}");
        assert_eq!(decode::<String>(text), None, "{text:?}");
    }
    let deep = "[".repeat(100_000);
    assert_eq!(decode::<Vec<Vec<i32>>>(&deep), None);
}
