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

/// Translates one module with a `vs_main` and `fs_main` entry point. Bindings
/// map to the register of the same number. `builtin` marks our own shaders,
/// whose loops are known to end and must not be unrolled.
pub(crate) fn translate(source: &str, builtin: bool) -> Result<Translated, String> {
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
    let mut code = String::new();
    let reflection = hlsl::Writer::new(&mut code, &options, &pipeline)
        .write(&module, &info, None)
        .map_err(|e| e.to_string())?;
    let mut vertex = String::from("vs_main");
    let mut fragment = String::from("fs_main");
    for (entry, name) in module.entry_points.iter().zip(reflection.entry_point_names) {
        let name = name.map_err(|e| e.to_string())?;
        match entry.stage {
            naga::ShaderStage::Vertex => vertex = name,
            naga::ShaderStage::Fragment => fragment = name,
            _ => {}
        }
    }
    if builtin {
        // FXC otherwise tries to unroll, which multiplies the code size.
        code = code.replace("while(true) {", "[loop] while(true) {");
    }
    Ok(Translated {
        code,
        vertex,
        fragment,
    })
}
