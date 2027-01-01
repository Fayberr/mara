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
}
