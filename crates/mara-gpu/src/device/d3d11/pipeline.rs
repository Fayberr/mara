//! Shaders and fixed function state. Built-ins come from the checked in DXBC;
//! application shaders are translated by naga and compiled with the system
//! compiler, which is only loaded once an app asks for it.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32G32B32A32_UINT,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HRESULT, Interface, PCSTR, s, w};

use super::{Blend, GpuError, Pipeline, ShaderId, error};
use crate::shader::{Builtin, hlsl};

macro_rules! dxbc {
    ($name:literal) => {
        (
            include_bytes!(concat!("../../dxbc/", $name, "_vs.dxbc")).as_slice(),
            include_bytes!(concat!("../../dxbc/", $name, "_ps.dxbc")).as_slice(),
        )
    };
}

fn bytecode(builtin: Builtin) -> (&'static [u8], &'static [u8]) {
    match builtin {
        Builtin::Prim => dxbc!("prim"),
        Builtin::PrimSingle => dxbc!("prim_single"),
        Builtin::Composite => dxbc!("composite"),
        Builtin::Effects => dxbc!("effects"),
        Builtin::Glass => dxbc!("glass"),
        Builtin::Video => dxbc!("video"),
    }
}

struct Program {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
}

pub(super) struct Shaders {
    builtins: Vec<(Builtin, Program)>,
    custom: Vec<Program>,
    /// Instance attributes of the prim vertex shaders.
    layout: ID3D11InputLayout,
}

fn program(device: &ID3D11Device, vertex: &[u8], pixel: &[u8]) -> Result<Program, GpuError> {
    let mut vs = None;
    let mut ps = None;
    // SAFETY: the bytecode slices are complete shader containers.
    unsafe {
        device
            .CreateVertexShader(vertex, None, Some(&mut vs))
            .map_err(|e| error("CreateVertexShader", e))?;
        device
            .CreatePixelShader(pixel, None, Some(&mut ps))
            .map_err(|e| error("CreatePixelShader", e))?;
    }
    match (vs, ps) {
        (Some(vertex), Some(pixel)) => Ok(Program { vertex, pixel }),
        _ => Err(GpuError::new("shader creation returned nothing")),
    }
}

impl Shaders {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self, GpuError> {
        let mut builtins = Vec::new();
        for builtin in crate::shader::BUILTINS {
            let (vertex, pixel) = bytecode(builtin);
            builtins.push((builtin, program(device, vertex, pixel)?));
        }
        let element = |index: u32| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: s!("LOC"),
            SemanticIndex: index,
            Format: if index == 9 {
                DXGI_FORMAT_R32G32B32A32_UINT
            } else {
                DXGI_FORMAT_R32G32B32A32_FLOAT
            },
            InputSlot: 0,
            AlignedByteOffset: 16 * index,
            InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
            InstanceDataStepRate: 1,
        };
        let elements: [D3D11_INPUT_ELEMENT_DESC; 10] = std::array::from_fn(|i| element(i as u32));
        let mut layout = None;
        // SAFETY: the elements match the vertex shader's input signature.
        unsafe {
            device.CreateInputLayout(&elements, bytecode(Builtin::Prim).0, Some(&mut layout))
        }
        .map_err(|e| error("CreateInputLayout", e))?;
        let layout = layout.ok_or_else(|| GpuError::new("no input layout"))?;
        Ok(Self {
            builtins,
            custom: Vec::new(),
            layout,
        })
    }

    /// Binds the vertex and pixel shader; false for an unknown pipeline.
    pub(super) fn bind(&self, context: &ID3D11DeviceContext, pipeline: Pipeline) -> bool {
        let (program, instanced) = match pipeline {
            Pipeline::Builtin(builtin) => (
                self.builtins
                    .iter()
                    .find(|(b, _)| *b == builtin)
                    .map(|(_, p)| p),
                matches!(builtin, Builtin::Prim | Builtin::PrimSingle),
            ),
            Pipeline::Custom(id) => (self.custom.get(id.0 as usize), false),
        };
        let Some(program) = program else {
            return false;
        };
        // SAFETY: shaders and layout belong to the context's device.
        unsafe {
            if instanced {
                context.IASetInputLayout(&self.layout);
            } else {
                context.IASetInputLayout(None);
            }
            context.VSSetShader(&program.vertex, None);
            context.PSSetShader(&program.pixel, None);
        }
        true
    }

    pub(super) fn create(&mut self, device: &ID3D11Device, wgsl: &str) -> Result<ShaderId, String> {
        let translated = hlsl::translate(wgsl, false)?;
        let compile = compiler()?;
        let vertex = run(compile, &translated.code, &translated.vertex, s!("vs_5_0"))?;
        let pixel = run(
            compile,
            &translated.code,
            &translated.fragment,
            s!("ps_5_0"),
        )?;
        let program = program(device, &vertex, &pixel).map_err(|e| e.to_string())?;
        self.custom.push(program);
        Ok(ShaderId(self.custom.len() as u32 - 1))
    }
}

pub(super) type Compile = unsafe extern "system" fn(
    *const c_void,
    usize,
    PCSTR,
    *const c_void,
    *const c_void,
    PCSTR,
    PCSTR,
    u32,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

/// `D3DCompile` from the compiler that ships with Windows 8 and later.
pub(super) fn compiler() -> Result<Compile, String> {
    // SAFETY: loads a system library by its well known name.
    let module = unsafe { LoadLibraryW(w!("d3dcompiler_47.dll")) }
        .map_err(|e| format!("no shader compiler: {e}"))?;
    // SAFETY: the export name is a valid C string.
    let address = unsafe { GetProcAddress(module, s!("D3DCompile")) }
        .ok_or_else(|| "D3DCompile is missing".to_owned())?;
    // SAFETY: `D3DCompile` has exactly this signature (d3dcompiler.h).
    Ok(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(address) })
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: a blob's pointer and size describe one live allocation.
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
}

pub(super) fn run(
    compile: Compile,
    source: &str,
    entry: &str,
    target: PCSTR,
) -> Result<Vec<u8>, String> {
    let entry = std::ffi::CString::new(entry).map_err(|e| e.to_string())?;
    let mut code = std::ptr::null_mut();
    let mut errors = std::ptr::null_mut();
    // SAFETY: all pointers are valid for the call; the out pointers receive
    // blobs that we take ownership of below.
    let result = unsafe {
        compile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            std::ptr::null(),
            std::ptr::null(),
            PCSTR(entry.as_ptr().cast()),
            target,
            // D3DCOMPILE_OPTIMIZATION_LEVEL1: apps compile at run time.
            0,
            0,
            &mut code,
            &mut errors,
        )
    };
    // SAFETY: non null results are owned ID3DBlob references.
    let errors = (!errors.is_null()).then(|| unsafe { ID3DBlob::from_raw(errors) });
    // SAFETY: as above.
    let code = (!code.is_null()).then(|| unsafe { ID3DBlob::from_raw(code) });
    if result.is_err() {
        let message = errors
            .as_ref()
            .map(|e| String::from_utf8_lossy(blob_bytes(e)).into_owned())
            .unwrap_or_default();
        return Err(format!("shader compilation failed: {message}"));
    }
    code.map(|c| blob_bytes(&c).to_vec())
        .ok_or_else(|| "the compiler returned no code".to_owned())
}

pub(super) fn blend_state(
    device: &ID3D11Device,
    blend: Blend,
) -> Result<ID3D11BlendState, GpuError> {
    let (dst, alpha_dst) = match blend {
        Blend::Over => (D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_INV_SRC_ALPHA),
        Blend::Replace => (D3D11_BLEND_ZERO, D3D11_BLEND_ZERO),
        Blend::DualOver => (D3D11_BLEND_INV_SRC1_COLOR, D3D11_BLEND_INV_SRC1_ALPHA),
    };
    let target = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: (blend != Blend::Replace).into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: dst,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: alpha_dst,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = target;
    let mut state = None;
    // SAFETY: valid description and out pointer.
    unsafe { device.CreateBlendState(&desc, Some(&mut state)) }
        .map_err(|e| error("CreateBlendState", e))?;
    state.ok_or_else(|| GpuError::new("no blend state"))
}

pub(super) fn rasterizer(device: &ID3D11Device) -> Result<ID3D11RasterizerState, GpuError> {
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        DepthClipEnable: true.into(),
        ScissorEnable: true.into(),
        ..D3D11_RASTERIZER_DESC::default()
    };
    let mut state = None;
    // SAFETY: valid description and out pointer.
    unsafe { device.CreateRasterizerState(&desc, Some(&mut state)) }
        .map_err(|e| error("CreateRasterizerState", e))?;
    state.ok_or_else(|| GpuError::new("no rasterizer state"))
}
