//! The built-in shaders, written once in WGSL. Direct3D 11 gets HLSL that naga
//! translated ahead of time (checked in under `src/hlsl`) and the DXBC the
//! Microsoft compiler made from it (`src/dxbc`), so a Windows app loads no
//! shader compiler unless it uses its own shaders.

/// One built-in shader module. Vertex entry `vs_main`, fragment entry `fs_main`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Builtin {
    /// Instanced primitives with dual source blending.
    Prim,
    /// Instanced primitives for devices without dual source blending.
    PrimSingle,
    Composite,
    Effects,
    Glass,
    Video,
}

/// Every built-in, in the order device pipeline tables use.
#[cfg(any(windows, test))]
pub(crate) const BUILTINS: [Builtin; 6] = [
    Builtin::Prim,
    Builtin::PrimSingle,
    Builtin::Composite,
    Builtin::Effects,
    Builtin::Glass,
    Builtin::Video,
];

// Direct3D loads the checked-in translations, so only the wgpu backend and the
// test that keeps them current need the WGSL text.
#[cfg(any(not(windows), test))]
const COMMON: &str = concat!(
    include_str!("../wgsl/common.wgsl"),
    include_str!("../wgsl/coverage.wgsl")
);

#[cfg(any(not(windows), test))]
impl Builtin {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Prim => "prim",
            Self::PrimSingle => "prim_single",
            Self::Composite => "composite",
            Self::Effects => "effects",
            Self::Glass => "glass",
            Self::Video => "video",
        }
    }

    /// The complete WGSL module.
    pub(crate) fn wgsl(self) -> String {
        match self {
            Self::Prim => [
                "enable dual_source_blending;\n",
                COMMON,
                include_str!("../wgsl/prim.wgsl"),
                include_str!("../wgsl/prim_dual.wgsl"),
            ]
            .concat(),
            Self::PrimSingle => [
                COMMON,
                include_str!("../wgsl/prim.wgsl"),
                include_str!("../wgsl/prim_single.wgsl"),
            ]
            .concat(),
            Self::Composite => [COMMON, include_str!("../wgsl/composite.wgsl")].concat(),
            Self::Effects => [COMMON, include_str!("../wgsl/effects.wgsl")].concat(),
            Self::Glass => [COMMON, include_str!("../wgsl/glass.wgsl")].concat(),
            Self::Video => [COMMON, include_str!("../wgsl/video.wgsl")].concat(),
        }
    }
}

#[cfg(any(windows, test))]
pub(crate) mod hlsl;

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    #[test]
    fn checked_in_hlsl_is_current_and_compiled() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let bless = std::env::var_os("MARA_BLESS_SHADERS").is_some();
        let manifest = std::fs::read_to_string(dir.join("dxbc/manifest.txt")).unwrap_or_default();
        let mut stale = Vec::new();
        let mut uncompiled = Vec::new();
        for builtin in BUILTINS {
            let name = builtin.name();
            let translated = hlsl::translate(&builtin.wgsl(), true).expect(name).code;
            let path = dir.join(format!("hlsl/{name}.hlsl"));
            if bless {
                std::fs::write(&path, &translated).expect("write hlsl");
            }
            let checked_in = std::fs::read_to_string(&path).unwrap_or_default();
            if checked_in.replace("\r\n", "\n") != translated {
                stale.push(name);
            }
            let line = format!("{name} {:016x}", hash(translated.as_bytes()));
            if !manifest.lines().any(|l| l == line) {
                uncompiled.push(line);
            }
        }
        assert!(
            stale.is_empty(),
            "stale HLSL for {stale:?}: run the tests with MARA_BLESS_SHADERS=1"
        );
        assert!(
            uncompiled.is_empty(),
            "DXBC is stale for {uncompiled:?}: run examples/compile_shaders on Windows"
        );
    }

    /// Windows translates effects while the program runs, so it has to work for every one.
    #[cfg(feature = "effects")]
    #[test]
    fn every_finished_effect_translates_to_hlsl() {
        use mara_ui::{Effect, EffectImage, Image};

        let image = Image::from_premul_bgra8(1, 1, vec![u32::MAX].into()).expect("one pixel");
        let all = Effect::new(
            "fn paint(at: Place) -> vec4<f32> {
                let light = noise(at.pos) + turbulence(at.pos, 3) + params.list[1].x;
                let color = over(image(0, at.uv * light), picture(at.pos + at.pointer));
                return blend(color, params.color, at.hover * at.time + image_size(0).x);
            }",
        )
        .param("list", [0.5, 1.0])
        .param("color", mara_types::Color::WHITE)
        .image(EffectImage::new(image).sharp().repeat());
        for (name, effect) in mara_ui::effects::every().into_iter().chain([("all", all)]) {
            let source = format!("{}\n{}", effect.wgsl(), crate::render::PRELUDE);
            let hlsl = hlsl::translate(&source, false).unwrap_or_else(|e| panic!("{name}: {e}"));
            // Shader model 5.0 has no gradients in loops, and the helpers need none.
            assert!(!hlsl.code.contains(".Sample("), "{name}");
            assert!(
                hlsl.code.contains(&hlsl.fragment) && hlsl.code.contains("paint("),
                "{name}"
            );
        }
    }

    /// The shaders of `mara-3d`, put together as it does.
    #[cfg(feature = "3d")]
    fn plain_scene() -> &'static str {
        concat!(
            include_str!("../../../mara-3d/src/shaders/shared.wgsl"),
            "}\n",
            include_str!("../../../mara-3d/src/shaders/light.wgsl"),
            include_str!("../../../mara-3d/src/shaders/scene.wgsl")
        )
    }

    /// Those for model files: meshes that are still or bend, surfaces that are whole or cut.
    #[cfg(feature = "3d")]
    #[test]
    fn the_shaders_of_models_translate_to_hlsl() {
        let bones = "    bones: array<vec4<f32>, 3840>,\n}\n";
        for (close, corner) in [
            (
                "}\n",
                include_str!("../../../mara-3d/src/shaders/still.wgsl"),
            ),
            (
                bones,
                include_str!("../../../mara-3d/src/shaders/skinned.wgsl"),
            ),
        ] {
            for end in [
                include_str!("../../../mara-3d/src/shaders/solid.wgsl"),
                include_str!("../../../mara-3d/src/shaders/cut.wgsl"),
            ] {
                let source = [
                    include_str!("../../../mara-3d/src/shaders/shared.wgsl"),
                    close,
                    include_str!("../../../mara-3d/src/shaders/light.wgsl"),
                    corner,
                    include_str!("../../../mara-3d/src/shaders/rich.wgsl"),
                    end,
                ]
                .concat();
                let hlsl = hlsl::translate_space(&source).unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(hlsl.depth.as_deref(), Some("vs_depth"));
                // Gradients only outside of loops and branches, as in the test below.
                let body = hlsl.code.find(&format!(" {}(", hlsl.fragment));
                let body = &hlsl.code[body.expect("a body")..];
                assert_eq!(hlsl.code.matches(".Sample(").count(), 3);
                assert_eq!(body.matches(".Sample(").count(), 3);
                let last = body.rfind(".Sample(").expect("reads");
                assert!(!body[..last].contains("if ("));
                if let Some(edge) = body.find("fwidth(") {
                    assert!(!body[..edge].contains("if ("));
                    assert!(hlsl.code.contains("SV_Coverage"));
                }
            }
        }
    }

    /// Windows translates it while the program runs.
    #[cfg(feature = "3d")]
    #[test]
    fn the_shader_of_3d_scenes_translates_to_hlsl() {
        let source = plain_scene();
        let hlsl = hlsl::translate_space(source).expect("translates");
        assert!(!hlsl.code.contains("SamplerHeap"), "{}", hlsl.code);
        assert_eq!(hlsl.depth.as_deref(), Some("vs_depth"));
        for entry in [&hlsl.vertex, &hlsl.fragment] {
            assert!(hlsl.code.contains(&format!(" {entry}(")), "{entry}");
        }
        // Shader model 5.0 has gradients only outside of loops and branches.
        let sampled = hlsl.code.find(".Sample(").expect("reads the picture");
        let body = hlsl
            .code
            .find(&format!(" {}(", hlsl.fragment))
            .expect("a body");
        assert!(sampled > body && !hlsl.code[body..sampled].contains("if ("));
        assert_eq!(hlsl.code.matches(".Sample(").count(), 1);
    }

    /// Everything a 3D picture may bind, in one shader.
    #[cfg(feature = "3d")]
    #[test]
    fn samplers_of_3d_pictures_get_registers_of_their_own() {
        let hlsl = hlsl::translate_space(
            "@group(0) @binding(0) var<uniform> seen: mat4x4<f32>;
             @group(0) @binding(1) var color: texture_2d<f32>;
             @group(0) @binding(4) var map: texture_depth_2d;
             @group(0) @binding(5) var soft: sampler;
             @group(0) @binding(6) var nearer: sampler_comparison;
             struct Out { @builtin(position) at: vec4<f32>, @location(0) uv: vec2<f32> }
             @vertex fn vs_main(@location(0) at: vec3<f32>, @location(1) step: vec4<f32>) -> Out {
                 return Out(seen * vec4<f32>(at + step.xyz, 1.0), at.xy);
             }
             @vertex fn vs_depth(@location(0) at: vec3<f32>) -> @builtin(position) vec4<f32> {
                 return seen * vec4<f32>(at, 1.0);
             }
             @fragment fn fs_main(in: Out) -> @location(0) vec4<f32> {
                 let lit = textureSampleCompareLevel(map, nearer, in.uv, 0.5);
                 return textureSample(color, soft, in.uv) * lit;
             }",
        )
        .expect("translates");
        for line in [
            "SamplerState soft : register(s5);",
            "SamplerComparisonState nearer : register(s6);",
            "register(t4)",
            "register(t1)",
            "register(b0)",
            "LOC1",
        ] {
            assert!(hlsl.code.contains(line), "{line} in\n{}", hlsl.code);
        }
        assert!(hlsl.code.contains(".Sample(soft"), "{}", hlsl.code);
        assert!(
            hlsl.code.contains(".SampleCmpLevelZero(nearer"),
            "{}",
            hlsl.code
        );
        assert!(!hlsl.code.contains("naga"), "{}", hlsl.code);
        assert_eq!(hlsl.depth.as_deref(), Some("vs_depth"));
    }

    /// Direct3D 11 connects the two stages by register, so both have to list the same.
    #[cfg(feature = "3d")]
    #[test]
    fn what_a_3d_fragment_does_not_take_is_not_handed_over() {
        let hlsl = hlsl::translate_space(
            "struct Out {
                 @location(0) unused: vec3<f32>,
                 @location(1) color: vec4<f32>,
                 @builtin(position) at: vec4<f32>,
             }
             @vertex fn vs_main(@location(0) at: vec3<f32>) -> Out {
                 return Out(at, vec4<f32>(1.0), vec4<f32>(at, 1.0));
             }
             @fragment fn fs_main(@location(1) color: vec4<f32>) -> @location(0) vec4<f32> {
                 return color;
             }",
        )
        .expect("translates");
        let start = hlsl.code.find("struct VertexOutput_").expect("an output");
        let output = hlsl.code[start..].split('}').next().unwrap_or_default();
        assert!(output.contains(": LOC1;"), "{output}");
        assert!(output.contains(": SV_Position;"), "{output}");
        assert!(!output.contains(": LOC0;"), "{output}");
    }
}
