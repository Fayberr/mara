//! WGSL to HLSL (shader model 5.0) through naga.

use naga::back::hlsl;
use naga::valid::{Capabilities, ValidationFlags, Validator};

pub(crate) struct Translated {
    pub(crate) code: String,
    /// The HLSL names of `vs_main` and `fs_main`, which naga may rename.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) vertex: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fragment: String,
}

/// The module of a 3D picture in HLSL.
#[cfg(feature = "3d")]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Space {
    pub(crate) code: String,
    pub(crate) vertex: String,
    pub(crate) fragment: String,
    /// The name of `vs_depth`, if there is one.
    pub(crate) depth: Option<String>,
}

/// Translates a [`mara_scene::SpaceShader`]. Attributes become `LOC0`, `LOC1` and so on.
#[cfg(feature = "3d")]
pub(crate) fn translate_space(source: &str) -> Result<Space, String> {
    let (code, names) = write(source, false, true)?;
    let find = |entry: &str| {
        let found = names.iter().find(|(name, _)| name == entry);
        found.map(|(_, translated)| translated.clone())
    };
    Ok(Space {
        code: plain_samplers(&code)?,
        vertex: find("vs_main").ok_or("it needs the function `vs_main`")?,
        fragment: find("fs_main").ok_or("it needs the function `fs_main`")?,
        depth: find("vs_depth"),
    })
}

/// naga finds samplers through a table that Direct3D 12 needs and shader model 5.0 cannot have.
/// This binds each one to the register of its number instead.
#[cfg(feature = "3d")]
fn plain_samplers(code: &str) -> Result<String, String> {
    let mut out = String::with_capacity(code.len());
    for line in code.lines() {
        if line.starts_with("SamplerState nagaSamplerHeap[")
            || line.starts_with("SamplerComparisonState nagaComparisonSamplerHeap[")
            || line.starts_with("StructuredBuffer<uint> nagaGroup0SamplerIndexArray ")
        {
            continue;
        }
        let declared = line.strip_prefix("static const ").and_then(|rest| {
            let (sampler, table) = rest.split_once(" = naga")?;
            let (_, index) = table.split_once("SamplerIndexArray[")?;
            Some((sampler, index.strip_suffix("]];")?))
        });
        match declared {
            Some((sampler, register)) => {
                out.push_str(&format!("{sampler} : register(s{register});"));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    if out.contains("SamplerHeap") || out.contains("SamplerIndexArray") {
        return Err("its samplers cannot be translated".into());
    }
    Ok(out)
}

/// Translates one module with a `vs_main` and `fs_main` entry point. Bindings
/// map to the register of the same number. `builtin` marks our own shaders,
/// whose loops are known to end and must not be unrolled.
pub(crate) fn translate(source: &str, builtin: bool) -> Result<Translated, String> {
    let (code, names) = write(source, builtin, false)?;
    let find = |entry: &str| {
        let found = names.iter().find(|(name, _)| name == entry);
        found.map_or_else(|| entry.to_owned(), |(_, translated)| translated.clone())
    };
    Ok(Translated {
        code,
        vertex: find("vs_main"),
        fragment: find("fs_main"),
    })
}

/// The HLSL of a module, and the name each entry point has there.
type Written = (String, Vec<(String, String)>);

/// `matched` leaves out what `vs_main` gives and `fs_main` does not take. Direct3D 11 connects the
/// two by register, in the order of the locations, so a gap would shift everything after it.
fn write(source: &str, builtin: bool, matched: bool) -> Result<Written, String> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::DUAL_SOURCE_BLENDING)
        .validate(&module)
        .map_err(|e| e.emit_to_string(source))?;
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V5_0,
        fake_missing_bindings: true,
        zero_initialize_workgroup_memory: false,
        force_loop_bounding: !builtin,
        ..hlsl::Options::default()
    };
    let pipeline = hlsl::PipelineOptions::default();
    let fragment = matched
        .then(|| hlsl::FragmentEntryPoint::new(&module, "fs_main"))
        .flatten();
    let mut code = String::new();
    let reflection = hlsl::Writer::new(&mut code, &options, &pipeline)
        .write(&module, &info, fragment.as_ref())
        .map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    for (entry, name) in module.entry_points.iter().zip(reflection.entry_point_names) {
        names.push((entry.name.clone(), name.map_err(|e| e.to_string())?));
    }
    if builtin {
        // FXC otherwise tries to unroll, which multiplies the code size.
        code = code.replace("while(true) {", "[loop] while(true) {");
    }
    Ok((code, names))
}
