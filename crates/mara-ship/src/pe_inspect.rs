//! Minimal PE `.rsrc` reader for verifying cross-built Windows executables.

use crate::winres::Resource;

/// Reads numeric-ID resources out of a PE32+ (`.exe`) `.rsrc` section.
pub fn parse_pe_resources(pe: &[u8]) -> Result<Vec<Resource>, String> {
    if pe.len() < 0x40 || &pe[0..2] != b"MZ" {
        return Err("not a PE executable (missing MZ header)".into());
    }
    let pe_off = u32::from_le_bytes(pe[0x3c..0x40].try_into().unwrap_or([0; 4])) as usize;
    if pe_off + 24 > pe.len() || &pe[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err("invalid PE signature".into());
    }
    let num_sections = u16::from_le_bytes([pe[pe_off + 6], pe[pe_off + 7]]) as usize;
    let opt_size = u16::from_le_bytes([pe[pe_off + 20], pe[pe_off + 21]]) as usize;
    let sec_table = pe_off + 24 + opt_size;

    let mut rsrc_rva = 0u32;
    let mut rsrc_raw = 0usize;
    let mut rsrc_size = 0usize;
    for i in 0..num_sections {
        let off = sec_table + i * 40;
        if off + 40 > pe.len() {
            return Err("truncated PE section table".into());
        }
        let name = &pe[off..off + 8];
        if name.starts_with(b".rsrc") {
            let vsize = u32::from_le_bytes(pe[off + 8..off + 12].try_into().unwrap_or([0; 4]));
            rsrc_rva = u32::from_le_bytes(pe[off + 12..off + 16].try_into().unwrap_or([0; 4]));
            let rsize = u32::from_le_bytes(pe[off + 16..off + 20].try_into().unwrap_or([0; 4]));
            rsrc_raw =
                u32::from_le_bytes(pe[off + 20..off + 24].try_into().unwrap_or([0; 4])) as usize;
            rsrc_size = (vsize.max(rsize)) as usize;
            break;
        }
    }
    if rsrc_size == 0 || rsrc_raw + rsrc_size.min(pe.len().saturating_sub(rsrc_raw)) > pe.len() {
        return Err("PE has no .rsrc section".into());
    }
    let rsrc_end = (rsrc_raw + rsrc_size).min(pe.len());
    let rsrc = &pe[rsrc_raw..rsrc_end];

    let mut out = Vec::new();
    for (res_type, id_off) in read_dir(rsrc, 0)? {
        if id_off & 0x8000_0000 == 0 {
            continue;
        }
        for (id, lang_off) in read_dir(rsrc, (id_off & 0x7fff_ffff) as usize)? {
            if lang_off & 0x8000_0000 == 0 {
                continue;
            }
            for (lang, data_off) in read_dir(rsrc, (lang_off & 0x7fff_ffff) as usize)? {
                let d = data_off as usize;
                if d + 16 > rsrc.len() {
                    return Err("truncated IMAGE_RESOURCE_DATA_ENTRY".into());
                }
                let data_rva = u32::from_le_bytes(rsrc[d..d + 4].try_into().unwrap_or([0; 4]));
                let data_len =
                    u32::from_le_bytes(rsrc[d + 4..d + 8].try_into().unwrap_or([0; 4])) as usize;
                let rel = data_rva
                    .checked_sub(rsrc_rva)
                    .ok_or("resource data RVA precedes .rsrc")? as usize;
                if rel + data_len > rsrc.len() {
                    return Err("resource data out of .rsrc bounds".into());
                }
                out.push(Resource {
                    res_type: res_type as u16,
                    id: id as u16,
                    lang: lang as u16,
                    data: rsrc[rel..rel + data_len].to_vec(),
                });
            }
        }
    }
    Ok(out)
}

fn read_dir(rsrc: &[u8], off: usize) -> Result<Vec<(u32, u32)>, String> {
    if off + 16 > rsrc.len() {
        return Err("truncated resource directory".into());
    }
    let named = u16::from_le_bytes([rsrc[off + 12], rsrc[off + 13]]) as usize;
    let id_count = u16::from_le_bytes([rsrc[off + 14], rsrc[off + 15]]) as usize;
    let total = named + id_count;
    let mut entries = Vec::with_capacity(id_count);
    for i in 0..total {
        let e = off + 16 + i * 8;
        if e + 8 > rsrc.len() {
            return Err("truncated resource directory entry".into());
        }
        let name_or_id = u32::from_le_bytes(rsrc[e..e + 4].try_into().unwrap_or([0; 4]));
        let val = u32::from_le_bytes(rsrc[e + 4..e + 8].try_into().unwrap_or([0; 4]));
        if i >= named {
            entries.push((name_or_id, val));
        }
    }
    Ok(entries)
}
