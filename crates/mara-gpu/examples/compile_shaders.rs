//! Compiles the checked-in HLSL with Microsoft's compiler. Run on Windows after
//! changing a shader, then copy the output into `src/dxbc`:
//!
//! ```text
//! compile_shaders.exe <output-directory>
//! ```
//!
//! The HLSL is embedded at build time, so the exe runs anywhere. A second
//! argument reads `<name>.hlsl` from that directory instead.

#[cfg(not(windows))]
fn main() {
    eprintln!("compile_shaders needs d3dcompiler_47.dll, run it on Windows");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows_main::run()
}

#[cfg(windows)]
mod windows_main {
    use std::path::PathBuf;
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    use windows::core::{PCSTR, s};

    const SHADERS: [(&str, &str); 6] = [
        ("prim", include_str!("../src/hlsl/prim.hlsl")),
        ("prim_single", include_str!("../src/hlsl/prim_single.hlsl")),
        ("composite", include_str!("../src/hlsl/composite.hlsl")),
        ("effects", include_str!("../src/hlsl/effects.hlsl")),
        ("glass", include_str!("../src/hlsl/glass.hlsl")),
        ("video", include_str!("../src/hlsl/video.hlsl")),
    ];

    fn hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let out: PathBuf = std::env::args_os()
            .nth(1)
            .ok_or("pass an output directory")?
            .into();
        std::fs::create_dir_all(&out)?;
        let mut manifest = String::new();
        // A second argument compiles HLSL from a directory instead, to try edits.
        let from: Option<PathBuf> = std::env::args_os().nth(2).map(Into::into);
        for (name, embedded) in SHADERS {
            let source = match &from {
                Some(dir) => match std::fs::read_to_string(dir.join(format!("{name}.hlsl"))) {
                    Ok(source) => source,
                    Err(_) => continue,
                },
                None => embedded.to_owned(),
            };
            // Line endings follow the checkout; the manifest hashes the LF form.
            let source = source.replace("\r\n", "\n");
            for (stage, entry, target) in [
                ("vs", s!("vs_main"), s!("vs_5_0")),
                ("ps", s!("fs_main"), s!("ps_5_0")),
            ] {
                let started = std::time::Instant::now();
                let code =
                    compile(&source, entry, target).map_err(|e| format!("{name} {stage}: {e}"))?;
                println!(
                    "{name}_{stage}: {} bytes in {:.0} ms",
                    code.len(),
                    started.elapsed().as_secs_f64() * 1000.0
                );
                std::fs::write(out.join(format!("{name}_{stage}.dxbc")), code)?;
            }
            manifest.push_str(&format!("{name} {:016x}\n", hash(source.as_bytes())));
        }
        std::fs::write(out.join("manifest.txt"), manifest)?;
        Ok(())
    }

    fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>, String> {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        // SAFETY: the source pointer and length describe `source`, the strings
        // are nul terminated and both outputs outlive the call.
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                entry,
                target,
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut code,
                Some(&mut errors),
            )
        };
        let text = |blob: &ID3DBlob| {
            // SAFETY: a blob owns `GetBufferSize` bytes at `GetBufferPointer`.
            unsafe {
                std::slice::from_raw_parts(
                    blob.GetBufferPointer().cast::<u8>(),
                    blob.GetBufferSize(),
                )
            }
        };
        if let Err(e) = result {
            let message = errors.map(|b| String::from_utf8_lossy(text(&b)).into_owned());
            return Err(message.unwrap_or_else(|| e.to_string()));
        }
        code.map(|b| text(&b).to_vec())
            .ok_or_else(|| "no bytecode".into())
    }
}
