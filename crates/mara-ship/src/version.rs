//! Pure-Rust Windows `VS_VERSIONINFO` (`RT_VERSION`, id 1) encoder and parser.

use crate::manifest::{parse_version_quad, version_quad};
use std::collections::BTreeMap;

/// Metadata embedded into Windows executable version resources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    pub company_name: String,
    pub file_description: String,
    pub file_version: String,
    pub internal_name: String,
    pub original_filename: String,
    pub product_name: String,
    pub product_version: String,
}

impl VersionInfo {
    /// Encodes a valid `VS_VERSIONINFO` resource block (US English, Unicode `040904B0`).
    pub fn encode(&self) -> Vec<u8> {
        let [fv_maj, fv_min, fv_pat, fv_bld] = parse_version_quad(&self.file_version);
        let [pv_maj, pv_min, pv_pat, pv_bld] = parse_version_quad(&self.product_version);

        // VS_FIXEDFILEINFO (52 bytes)
        let mut fixed = Vec::with_capacity(52);
        fixed.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
        fixed.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
        fixed.extend_from_slice(&((u32::from(fv_maj) << 16) | u32::from(fv_min)).to_le_bytes());
        fixed.extend_from_slice(&((u32::from(fv_pat) << 16) | u32::from(fv_bld)).to_le_bytes());
        fixed.extend_from_slice(&((u32::from(pv_maj) << 16) | u32::from(pv_min)).to_le_bytes());
        fixed.extend_from_slice(&((u32::from(pv_pat) << 16) | u32::from(pv_bld)).to_le_bytes());
        fixed.extend_from_slice(&0x3Fu32.to_le_bytes()); // dwFileFlagsMask
        fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileFlags
        fixed.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // VOS_NT_WINDOWS32
        fixed.extend_from_slice(&0x0001u32.to_le_bytes()); // VFT_APP
        fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileSubtype
        fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
        fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS
        debug_assert_eq!(fixed.len(), 52);

        let fv_quad = version_quad(&self.file_version);
        let pv_quad = version_quad(&self.product_version);
        let entries = [
            ("CompanyName", self.company_name.as_str()),
            ("FileDescription", self.file_description.as_str()),
            ("FileVersion", fv_quad.as_str()),
            ("InternalName", self.internal_name.as_str()),
            ("OriginalFilename", self.original_filename.as_str()),
            ("ProductName", self.product_name.as_str()),
            ("ProductVersion", pv_quad.as_str()),
        ];

        let mut string_children = Vec::new();
        for (key, val) in entries {
            align4(&mut string_children);
            let mut val_u16 = Vec::new();
            write_utf16z(&mut val_u16, val);
            let val_words = (val_u16.len() / 2) as u16;
            string_children.extend_from_slice(&block(key, 1, val_words, &val_u16, &[]));
        }

        let string_table = block("040904B0", 1, 0, &[], &string_children);
        let string_file_info = block("StringFileInfo", 1, 0, &[], &string_table);

        let translation = [0x0409u16.to_le_bytes(), 0x04B0u16.to_le_bytes()].concat();
        let var_entry = block(
            "Translation",
            0,
            translation.len() as u16,
            &translation,
            &[],
        );
        let var_file_info = block("VarFileInfo", 1, 0, &[], &var_entry);

        let mut children = Vec::new();
        children.extend_from_slice(&string_file_info);
        align4(&mut children);
        children.extend_from_slice(&var_file_info);

        block("VS_VERSION_INFO", 0, fixed.len() as u16, &fixed, &children)
    }
}

/// Parsed `VS_VERSIONINFO` summary returned by [`parse_version_info`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedVersionInfo {
    pub file_version: [u16; 4],
    pub product_version: [u16; 4],
    pub strings: BTreeMap<String, String>,
}

/// Parses a `VS_VERSIONINFO` block back into fixed versions and string entries.
pub fn parse_version_info(bytes: &[u8]) -> Result<ParsedVersionInfo, String> {
    if bytes.len() < 40 {
        return Err("VS_VERSIONINFO too short".into());
    }
    let block = read_block(bytes, false)?;
    if block.key != "VS_VERSION_INFO" {
        return Err(format!("unexpected root key {:?}", block.key));
    }
    if block.value_len < 52 || block.value.len() < 52 {
        return Err("VS_FIXEDFILEINFO missing".into());
    }
    let val = block.value;
    let children = block.children;
    let sig = u32::from_le_bytes(val[0..4].try_into().unwrap_or([0; 4]));
    if sig != 0xFEEF_04BD {
        return Err(format!("invalid VS_FIXEDFILEINFO signature {sig:#x}"));
    }
    let fv_ms = u32::from_le_bytes(val[8..12].try_into().unwrap_or([0; 4]));
    let fv_ls = u32::from_le_bytes(val[12..16].try_into().unwrap_or([0; 4]));
    let pv_ms = u32::from_le_bytes(val[16..20].try_into().unwrap_or([0; 4]));
    let pv_ls = u32::from_le_bytes(val[20..24].try_into().unwrap_or([0; 4]));

    let mut strings = BTreeMap::new();
    let mut off = 0usize;
    while off + 6 <= children.len() {
        let len = u16::from_le_bytes([children[off], children[off + 1]]) as usize;
        if len == 0 || off + len > children.len() {
            break;
        }
        let child = read_block(&children[off..off + len], false)?;
        if child.key == "StringFileInfo" {
            let cchildren = child.children;
            let mut st_off = 0usize;
            while st_off + 6 <= cchildren.len() {
                let st_len =
                    u16::from_le_bytes([cchildren[st_off], cchildren[st_off + 1]]) as usize;
                if st_len == 0 || st_off + st_len > cchildren.len() {
                    break;
                }
                let table = read_block(&cchildren[st_off..st_off + st_len], false)?;
                let entries = table.children;
                let mut e_off = 0usize;
                while e_off + 6 <= entries.len() {
                    let e_len = u16::from_le_bytes([entries[e_off], entries[e_off + 1]]) as usize;
                    if e_len == 0 || e_off + e_len > entries.len() {
                        break;
                    }
                    let entry = read_block(&entries[e_off..e_off + e_len], true)?;
                    strings.insert(entry.key, read_utf16z(entry.value));
                    e_off += align4_up(e_len);
                }
                st_off += align4_up(st_len);
            }
        }
        off += align4_up(len);
    }

    Ok(ParsedVersionInfo {
        file_version: [
            (fv_ms >> 16) as u16,
            (fv_ms & 0xffff) as u16,
            (fv_ls >> 16) as u16,
            (fv_ls & 0xffff) as u16,
        ],
        product_version: [
            (pv_ms >> 16) as u16,
            (pv_ms & 0xffff) as u16,
            (pv_ls >> 16) as u16,
            (pv_ls & 0xffff) as u16,
        ],
        strings,
    })
}

fn block(key: &str, w_type: u16, value_len: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    out.extend_from_slice(&value_len.to_le_bytes());
    out.extend_from_slice(&w_type.to_le_bytes());
    write_utf16z(&mut out, key);
    align4(&mut out);
    out.extend_from_slice(value);
    if !children.is_empty() {
        align4(&mut out);
        out.extend_from_slice(children);
    }
    let total = out.len() as u16;
    out[0..2].copy_from_slice(&total.to_le_bytes());
    out
}

struct RawBlock<'a> {
    key: String,
    value_len: u16,
    value: &'a [u8],
    children: &'a [u8],
}

fn read_block(buf: &[u8], text_value: bool) -> Result<RawBlock<'_>, String> {
    if buf.len() < 6 {
        return Err("version block too short".into());
    }
    let w_value_len = u16::from_le_bytes([buf[2], buf[3]]);
    let mut pos = 6usize;
    let mut key_units = Vec::new();
    while pos + 2 <= buf.len() {
        let u = u16::from_le_bytes([buf[pos], buf[pos + 1]]);
        pos += 2;
        if u == 0 {
            break;
        }
        key_units.push(u);
    }
    let key = String::from_utf16_lossy(&key_units);
    pos = align4_up(pos);
    let byte_val_len = if text_value {
        usize::from(w_value_len) * 2
    } else {
        usize::from(w_value_len)
    };
    let val_end = (pos + byte_val_len).min(buf.len());
    let value = &buf[pos..val_end];
    let child_start = align4_up(val_end).min(buf.len());
    Ok(RawBlock {
        key,
        value_len: w_value_len,
        value,
        children: &buf[child_start..],
    })
}

fn write_utf16z(out: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
}

fn read_utf16z(bytes: &[u8]) -> String {
    let mut units = Vec::new();
    for pair in bytes.as_chunks::<2>().0 {
        let u = u16::from_le_bytes(*pair);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn align4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn align4_up(n: usize) -> usize {
    (n + 3) & !3
}
