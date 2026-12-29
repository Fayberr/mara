use super::*;

/// A reply carrying `body` under the signature `sig`, as a peer could send it.
fn received(sig: &str, body: &[u8]) -> Result<Message> {
    let mut head = Encoder::new();
    head.write_value(&Value::Struct(vec![
        Value::Byte(HDR_SIGNATURE),
        // A peer may name it with a string, which has no length limit.
        Value::Variant(Box::new(if sig.len() > 255 {
            Value::String(sig.to_owned())
        } else {
            Value::Signature(sig.to_owned())
        })),
    ]))?;
    let fields = head.buf;
    let mut prefix = [0; 16];
    prefix[0] = b'l';
    prefix[12..16].copy_from_slice(&(fields.len() as u32).to_le_bytes());
    Message::decode(&prefix, &fields, body)
}

#[test]
fn a_list_of_nothing_is_refused_not_repeated_forever() {
    let four_bytes = [4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for sig in ["a()", "a{()()}", "()", "a(())"] {
        assert!(received(sig, &four_bytes).is_err(), "{sig}");
    }
}

#[test]
fn values_nested_without_end_are_refused() {
    // Each variant holding a variant is three bytes: signature "v".
    let body = [1, b'v', 0].repeat(200_000);
    assert!(received("v", &body).is_err());
    assert!(received(&"a".repeat(200), &[255; 64]).is_err());
    assert!(received(&"a".repeat(1_000_000), &[]).is_err());
}

#[test]
fn damaged_messages_never_panic() {
    let good = Message {
        msg_type: MSG_METHOD_CALL,
        flags: 0,
        serial: 7,
        path: Some("/StatusNotifierItem".into()),
        interface: Some("com.canonical.dbusmenu".into()),
        member: Some("Event".into()),
        error_name: None,
        reply_serial: None,
        destination: Some(":1.2".into()),
        sender: Some(":1.3".into()),
        body: vec![
            Value::Int32(3),
            Value::String("clicked".into()),
            Value::Variant(Box::new(Value::Array {
                elem_sig: "(sv)".into(),
                items: vec![Value::Struct(vec![
                    Value::String("k".into()),
                    Value::Variant(Box::new(Value::Uint64(9))),
                ])],
            })),
        ],
    }
    .encode()
    .expect("encode");
    let fields = u32::from_le_bytes([good[12], good[13], good[14], good[15]]) as usize;
    let rest = 16 + fields.next_multiple_of(8);
    // A fixed walk over every byte with values that move lengths about.
    for at in 0..good.len() {
        for value in [0, 1, 3, 7, 8, 0x7f, 0xff, b'a', b'v', b'(', b')', b'{'] {
            let mut bad = good.clone();
            bad[at] = value;
            let prefix: [u8; 16] = bad[..16].try_into().expect("prefix");
            let _ = Message::decode(&prefix, &bad[16..rest], &bad[rest..]);
        }
    }
}

#[test]
fn message_roundtrips_complex_body() {
    let msg = Message {
        msg_type: MSG_METHOD_CALL,
        flags: 0,
        serial: 7,
        path: Some("/org/freedesktop/Notifications".into()),
        interface: Some("org.freedesktop.Notifications".into()),
        member: Some("Notify".into()),
        error_name: None,
        reply_serial: None,
        destination: Some("org.freedesktop.Notifications".into()),
        sender: None,
        body: vec![
            Value::String("Mara".into()),
            Value::Uint32(42),
            Value::Array {
                elem_sig: "s".into(),
                items: vec![Value::String("ok".into()), Value::String("Open".into())],
            },
            Value::Dict {
                key_sig: "s".into(),
                val_sig: "v".into(),
                entries: vec![(
                    Value::String("suppress-sound".into()),
                    Value::Variant(Box::new(Value::Bool(true))),
                )],
            },
            Value::Int32(-1),
        ],
    };
    let bytes = msg.encode().expect("encode");
    let prefix: [u8; 16] = bytes[0..16].try_into().expect("prefix");
    let body_len = u32::from_le_bytes(prefix[4..8].try_into().expect("len")) as usize;
    let hdr_arr_len = u32::from_le_bytes(prefix[12..16].try_into().expect("hlen")) as usize;
    let hdr_padded = (hdr_arr_len + 7) & !7;
    let decoded = Message::decode(
        &prefix,
        &bytes[16..16 + hdr_padded],
        &bytes[16 + hdr_padded..16 + hdr_padded + body_len],
    )
    .expect("decode");
    assert_eq!(decoded.serial, 7);
    assert_eq!(decoded.member.as_deref(), Some("Notify"));
    assert_eq!(decoded.body, msg.body);
}
