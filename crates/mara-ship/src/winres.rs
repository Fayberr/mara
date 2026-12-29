//! Pure-Rust Windows `.res` and COFF `.obj` resource compiler.
//!
//! Produces `.rsrc$01` (directory tree + data entries with `ADDR32NB`
//! relocations) and `.rsrc$02` (aligned resource payloads) directly so neither
//! `rc.exe` nor `cvtres.exe` nor `windres` is needed on Windows or when
//! cross-compiling from Linux.

use crate::icon::{IcoFrame, encode_group_icon};
use crate::manifest::build_windows_manifest;
use crate::version::VersionInfo;
use std::collections::BTreeMap;

pub const RT_ICON: u16 = 3;
pub const RT_GROUP_ICON: u16 = 14;
pub const RT_VERSION: u16 = 16;
pub const RT_MANIFEST: u16 = 24;
pub const LANG_EN_US: u16 = 0x0409;

/// Target CPU architecture for COFF object generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoffArch {
    X86_64,
    Aarch64,
    X86,
}

impl CoffArch {
    /// Selects the COFF architecture matching `CARGO_CFG_TARGET_ARCH`.
    pub fn from_cargo_arch(arch: &str) -> Result<Self, String> {
        match arch {
            "x86_64" => Ok(Self::X86_64),
            "aarch64" => Ok(Self::Aarch64),
            "x86" => Ok(Self::X86),
            other => Err(format!("unsupported Windows COFF target arch: {other}")),
        }
    }

    fn machine(self) -> u16 {
        match self {
            Self::X86_64 => 0x8664,
            Self::Aarch64 => 0xAA64,
            Self::X86 => 0x014C,
        }
    }

    fn reloc_addr32nb(self) -> u16 {
        match self {
            Self::X86_64 => 0x0003,  // IMAGE_REL_AMD64_ADDR32NB
            Self::Aarch64 => 0x0002, // IMAGE_REL_ARM64_ADDR32NB
            Self::X86 => 0x0007,     // IMAGE_REL_I386_DIR32NB
        }
    }
}

/// A single numeric-ID Windows resource entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub res_type: u16,
    pub id: u16,
    pub lang: u16,
    pub data: Vec<u8>,
}

/// Collection of resources to pack into `.res` or COFF `.obj`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceSet {
    pub entries: Vec<Resource>,
}

impl ResourceSet {
    /// Builds the standard app resource set (icons, group icon, version info, manifest).
    pub fn for_app(
        app_id: &str,
        version: &str,
        company: &str,
        description: &str,
        product_name: &str,
        exe_filename: &str,
        icon_frames: &[IcoFrame],
    ) -> Self {
        let mut entries = Vec::new();
        for (i, frame) in icon_frames.iter().enumerate() {
            entries.push(Resource {
                res_type: RT_ICON,
                id: (i + 1) as u16,
                lang: LANG_EN_US,
                data: frame.png.clone(),
            });
        }
        if !icon_frames.is_empty() {
            entries.push(Resource {
                res_type: RT_GROUP_ICON,
                id: 1,
                lang: LANG_EN_US,
                data: encode_group_icon(icon_frames),
            });
        }
        let internal = exe_filename
            .strip_suffix(".exe")
            .unwrap_or(exe_filename)
            .to_string();
        let ver = VersionInfo {
            company_name: company.into(),
            file_description: description.into(),
            file_version: version.into(),
            internal_name: internal,
            original_filename: exe_filename.into(),
            product_name: product_name.into(),
            product_version: version.into(),
        };
        entries.push(Resource {
            res_type: RT_VERSION,
            id: 1,
            lang: LANG_EN_US,
            data: ver.encode(),
        });
        let manifest = build_windows_manifest(app_id, version, description);
        entries.push(Resource {
            res_type: RT_MANIFEST,
            id: 1,
            lang: LANG_EN_US,
            data: manifest.into_bytes(),
        });
        Self { entries }
    }

    /// Encodes a standard Windows `.res` binary file.
    pub fn encode_res(&self) -> Vec<u8> {
        let mut out = Vec::new();
        // Required 32-byte null resource header.
        out.extend_from_slice(&0u32.to_le_bytes()); // DataSize
        out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
        out.extend_from_slice(&[0xff, 0xff, 0x00, 0x00]); // Type = 0
        out.extend_from_slice(&[0xff, 0xff, 0x00, 0x00]); // Name = 0
        out.extend_from_slice(&[0u8; 16]); // DataVersion..Characteristics

        for res in &self.entries {
            align4(&mut out);
            out.extend_from_slice(&(res.data.len() as u32).to_le_bytes()); // DataSize
            out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
            out.extend_from_slice(&0xffffu16.to_le_bytes());
            out.extend_from_slice(&res.res_type.to_le_bytes());
            out.extend_from_slice(&0xffffu16.to_le_bytes());
            out.extend_from_slice(&res.id.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
            out.extend_from_slice(&0x0030u16.to_le_bytes()); // MemoryFlags
            out.extend_from_slice(&res.lang.to_le_bytes()); // LanguageId
            out.extend_from_slice(&0u32.to_le_bytes()); // Version
            out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
            out.extend_from_slice(&res.data);
        }
        align4(&mut out);
        out
    }

    /// Encodes a linkable Windows COFF `.obj` with `.rsrc$01` and `.rsrc$02` sections.
    pub fn encode_coff(&self, arch: CoffArch) -> Vec<u8> {
        // Group entries into sorted Type -> ID -> Lang hierarchy (required by PE spec).
        let mut tree: BTreeMap<u16, BTreeMap<u16, BTreeMap<u16, &[u8]>>> = BTreeMap::new();
        for res in &self.entries {
            tree.entry(res.res_type)
                .or_default()
                .entry(res.id)
                .or_default()
                .insert(res.lang, res.data.as_slice());
        }

        // Pre-compute sizes for exact offsets inside .rsrc$01.
        let type_count = tree.len();
        let mut id_table_off = 16 + type_count * 8;
        let mut id_offsets = Vec::with_capacity(type_count);
        for ids in tree.values() {
            id_offsets.push(id_table_off);
            id_table_off += 16 + ids.len() * 8;
        }
        let mut lang_table_off = id_table_off;
        let mut lang_offsets = Vec::new();
        for ids in tree.values() {
            let mut per_type = Vec::with_capacity(ids.len());
            for langs in ids.values() {
                per_type.push(lang_table_off);
                lang_table_off += 16 + langs.len() * 8;
            }
            lang_offsets.push(per_type);
        }
        let data_entries_off = lang_table_off;

        let mut rsrc01 = Vec::new();
        let mut rsrc02 = Vec::new();
        let mut relocs = Vec::<u32>::new(); // offsets in rsrc01 of OffsetToData fields

        // Root directory (types)
        write_dir_header(&mut rsrc01, type_count as u16);
        for (idx, (&res_type, _)) in tree.iter().enumerate() {
            write_dir_entry(
                &mut rsrc01,
                res_type as u32,
                (id_offsets[idx] as u32) | 0x8000_0000,
            );
        }
        // Level 2 directories (ids)
        for (t_idx, ids) in tree.values().enumerate() {
            debug_assert_eq!(rsrc01.len(), id_offsets[t_idx]);
            write_dir_header(&mut rsrc01, ids.len() as u16);
            for (i_idx, (&id, _)) in ids.iter().enumerate() {
                write_dir_entry(
                    &mut rsrc01,
                    id as u32,
                    (lang_offsets[t_idx][i_idx] as u32) | 0x8000_0000,
                );
            }
        }
        // Level 3 directories (languages)
        let mut next_data_entry = data_entries_off;
        let mut ordered_payloads: Vec<&[u8]> = Vec::new();
        for (t_idx, ids) in tree.values().enumerate() {
            for (i_idx, langs) in ids.values().enumerate() {
                debug_assert_eq!(rsrc01.len(), lang_offsets[t_idx][i_idx]);
                write_dir_header(&mut rsrc01, langs.len() as u16);
                for (&lang, &payload) in langs {
                    write_dir_entry(&mut rsrc01, lang as u32, next_data_entry as u32);
                    next_data_entry += 16;
                    ordered_payloads.push(payload);
                }
            }
        }
        // IMAGE_RESOURCE_DATA_ENTRY table + .rsrc$02 payloads
        debug_assert_eq!(rsrc01.len(), data_entries_off);
        for payload in ordered_payloads {
            while !rsrc02.len().is_multiple_of(8) {
                rsrc02.push(0);
            }
            let data_off = rsrc02.len() as u32;
            rsrc02.extend_from_slice(payload);

            let reloc_off = rsrc01.len() as u32;
            relocs.push(reloc_off);
            rsrc01.extend_from_slice(&data_off.to_le_bytes()); // OffsetToData (relocated)
            rsrc01.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // Size
            rsrc01.extend_from_slice(&0u32.to_le_bytes()); // CodePage
            rsrc01.extend_from_slice(&0u32.to_le_bytes()); // Reserved
        }
        while !rsrc02.len().is_multiple_of(8) {
            rsrc02.push(0);
        }

        // Assemble COFF object: Header (20) + 2 Section Headers (80) + .rsrc$01 + relocs + .rsrc$02 + 1 Symbol (18) + String Table (4)
        let rsrc01_ptr = 20 + 80;
        let rsrc01_reloc_ptr = rsrc01_ptr + rsrc01.len();
        let rsrc02_ptr = rsrc01_reloc_ptr + relocs.len() * 10;
        let symtab_ptr = rsrc02_ptr + rsrc02.len();

        let mut obj = Vec::with_capacity(symtab_ptr + 18 + 4);
        // IMAGE_FILE_HEADER
        obj.extend_from_slice(&arch.machine().to_le_bytes());
        obj.extend_from_slice(&2u16.to_le_bytes()); // NumberOfSections
        obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
        obj.extend_from_slice(&(symtab_ptr as u32).to_le_bytes());
        obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
        obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
        obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

        // Section 1: .rsrc$01
        let sec_flags: u32 = 0x4000_0040; // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ
        obj.extend_from_slice(b".rsrc$01");
        obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
        obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
        obj.extend_from_slice(&(rsrc01.len() as u32).to_le_bytes());
        obj.extend_from_slice(&(rsrc01_ptr as u32).to_le_bytes());
        obj.extend_from_slice(&(rsrc01_reloc_ptr as u32).to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
        obj.extend_from_slice(&(relocs.len() as u16).to_le_bytes());
        obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
        obj.extend_from_slice(&sec_flags.to_le_bytes());

        // Section 2: .rsrc$02
        obj.extend_from_slice(b".rsrc$02");
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&(rsrc02.len() as u32).to_le_bytes());
        obj.extend_from_slice(&(rsrc02_ptr as u32).to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToRelocations
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfRelocations
        obj.extend_from_slice(&0u16.to_le_bytes());
        obj.extend_from_slice(&sec_flags.to_le_bytes());

        // Raw data + relocations
        obj.extend_from_slice(&rsrc01);
        for off in relocs {
            obj.extend_from_slice(&off.to_le_bytes()); // VirtualAddress
            obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex (0 = .rsrc$02)
            obj.extend_from_slice(&arch.reloc_addr32nb().to_le_bytes());
        }
        obj.extend_from_slice(&rsrc02);

        // Symbol 0: .rsrc$02 section symbol
        obj.extend_from_slice(b".rsrc$02");
        obj.extend_from_slice(&0u32.to_le_bytes()); // Value
        obj.extend_from_slice(&2i16.to_le_bytes()); // SectionNumber (1-based: 2 = .rsrc$02)
        obj.extend_from_slice(&0u16.to_le_bytes()); // Type
        obj.push(3); // StorageClass = IMAGE_SYM_CLASS_STATIC
        obj.push(0); // NumberOfAuxSymbols

        // Empty string table (length = 4)
        obj.extend_from_slice(&4u32.to_le_bytes());
        obj
    }
}

/// Parses a Windows `.res` binary file back into its [`Resource`] entries.
pub fn parse_res(bytes: &[u8]) -> Result<Vec<Resource>, String> {
    if bytes.len() < 32 {
        return Err("res file shorter than 32-byte null header".into());
    }
    let mut off = 32usize;
    let mut out = Vec::new();
    while off + 32 <= bytes.len() {
        let data_size =
            u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap_or([0; 4])) as usize;
        let header_size =
            u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap_or([0; 4])) as usize;
        if header_size < 32 || off + header_size + data_size > bytes.len() {
            return Err("truncated res entry".into());
        }
        let type_marker = u16::from_le_bytes([bytes[off + 8], bytes[off + 9]]);
        let res_type = u16::from_le_bytes([bytes[off + 10], bytes[off + 11]]);
        let name_marker = u16::from_le_bytes([bytes[off + 12], bytes[off + 13]]);
        let id = u16::from_le_bytes([bytes[off + 14], bytes[off + 15]]);
        if type_marker != 0xffff || name_marker != 0xffff {
            return Err("string-named res entries not supported by parser".into());
        }
        let lang = u16::from_le_bytes([bytes[off + 22], bytes[off + 23]]);
        let data = bytes[off + header_size..off + header_size + data_size].to_vec();
        out.push(Resource {
            res_type,
            id,
            lang,
            data,
        });
        off = (off + header_size + data_size + 3) & !3;
    }
    Ok(out)
}

fn write_dir_header(out: &mut Vec<u8>, id_entries: u16) {
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    out.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    out.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    out.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    out.extend_from_slice(&id_entries.to_le_bytes());
}

fn write_dir_entry(out: &mut Vec<u8>, name_or_id: u32, offset_to_data: u32) {
    out.extend_from_slice(&name_or_id.to_le_bytes());
    out.extend_from_slice(&offset_to_data.to_le_bytes());
}

fn align4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}
