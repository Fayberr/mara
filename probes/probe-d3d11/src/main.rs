#[cfg(not(windows))]
fn main() {
    eprintln!("probe-d3d11 is Windows-only");
    std::process::exit(1);
}

#[cfg(windows)]
mod win_app {
    use probe_common::metrics;
    use probe_common::scene::{self, HEIGHT, WIDTH};
    use probe_common::{ProbeArgs, build_report, elapsed_ms};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::{null, null_mut};
    use std::time::Instant;
    use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        ID3DBlob,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
        D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
        D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, D3D11CreateDevice, ID3D11Buffer,
        ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
        ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::{
        DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING,
        DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2,
        IDXGISwapChain1,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRectEx, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
        DispatchMessageW, GetMessageW, KillTimer, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage,
        RegisterClassW, SW_SHOWNOACTIVATE, SetTimer, ShowWindow, TranslateMessage, WM_CLOSE,
        WM_DESTROY, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::{Interface, PCSTR, PCWSTR};

    const BLUR_LEVELS: usize = 4;
    const IDLE_TIMER_ID: usize = 1;
    const HLSL_SRC: &str = include_str!("shader.hlsl");

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SceneUniforms {
        resolution: [f32; 2],
        phase: f32,
        pad: f32,
        blobs: [[f32; 4]; 3],
        blob_colors: [[f32; 4]; 3],
        card_rects: [[f32; 4]; 40],
        card_colors: [[f32; 4]; 40],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BlurUniforms {
        texel: [f32; 2],
        offset: f32,
        pad: f32,
    }

    struct Target {
        width: u32,
        height: u32,
        rtv: ID3D11RenderTargetView,
        srv: ID3D11ShaderResourceView,
    }

    struct D3dState {
        device: ID3D11Device,
        ctx: ID3D11DeviceContext,
        swapchain: IDXGISwapChain1,
        backbuffer_rtv: ID3D11RenderTargetView,
        adapter_name: String,
        vs: ID3D11VertexShader,
        ps_scene: ID3D11PixelShader,
        ps_down: ID3D11PixelShader,
        ps_up: ID3D11PixelShader,
        ps_composite: ID3D11PixelShader,
        sampler: ID3D11SamplerState,
        scene_cb: ID3D11Buffer,
        blur_cb: ID3D11Buffer,
        scene_target: Target,
        down_targets: Vec<Target>,
        up_targets: Vec<Target>,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CLOSE => {
                // SAFETY: `hwnd` is our probe window created in `run`.
                let _ = unsafe { DestroyWindow(hwnd) };
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: exits this thread's message loop cleanly.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: forwarding unhandled messages to DefWindowProcW is standard.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn compile_shader(entry: &str, target: &str) -> Result<ID3DBlob, String> {
        let mut blob: Option<ID3DBlob> = None;
        let mut err_blob: Option<ID3DBlob> = None;
        let mut entry_c = entry.as_bytes().to_vec();
        entry_c.push(0);
        let mut target_c = target.as_bytes().to_vec();
        target_c.push(0);

        // SAFETY: `HLSL_SRC`, `entry_c`, and `target_c` are valid for the duration of the call.
        let hr = unsafe {
            D3DCompile(
                HLSL_SRC.as_ptr().cast::<c_void>(),
                HLSL_SRC.len(),
                PCSTR(null()),
                None,
                None,
                PCSTR(entry_c.as_ptr()),
                PCSTR(target_c.as_ptr()),
                0,
                0,
                &raw mut blob,
                Some(&raw mut err_blob),
            )
        };
        if let Err(e) = hr {
            let msg = err_blob
                .map(|b| {
                    // SAFETY: blob buffer is readable for `GetBufferSize()` bytes.
                    let slice = unsafe {
                        std::slice::from_raw_parts(
                            b.GetBufferPointer().cast::<u8>(),
                            b.GetBufferSize(),
                        )
                    };
                    String::from_utf8_lossy(slice).into_owned()
                })
                .unwrap_or_default();
            return Err(format!("D3DCompile({entry}) failed: {e} {msg}"));
        }
        blob.ok_or_else(|| format!("D3DCompile({entry}) returned null blob"))
    }

    fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
        // SAFETY: valid ID3DBlob guarantees pointer and size stay valid while borrowed.
        unsafe {
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
        }
    }

    fn create_target(device: &ID3D11Device, width: u32, height: u32) -> Result<Target, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width.max(1),
            Height: height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        // SAFETY: valid descriptor and output pointer.
        unsafe { device.CreateTexture2D(&desc, None, Some(&raw mut tex)) }
            .map_err(|e| format!("CreateTexture2D failed: {e}"))?;
        let tex = tex.ok_or("CreateTexture2D returned None")?;

        let mut rtv: Option<ID3D11RenderTargetView> = None;
        // SAFETY: `tex` was created with D3D11_BIND_RENDER_TARGET.
        unsafe { device.CreateRenderTargetView(&tex, None, Some(&raw mut rtv)) }
            .map_err(|e| format!("CreateRenderTargetView failed: {e}"))?;
        let rtv = rtv.ok_or("CreateRenderTargetView returned None")?;

        let mut srv: Option<ID3D11ShaderResourceView> = None;
        // SAFETY: `tex` was created with D3D11_BIND_SHADER_RESOURCE.
        unsafe { device.CreateShaderResourceView(&tex, None, Some(&raw mut srv)) }
            .map_err(|e| format!("CreateShaderResourceView failed: {e}"))?;
        let srv = srv.ok_or("CreateShaderResourceView returned None")?;

        Ok(Target {
            width: width.max(1),
            height: height.max(1),
            rtv,
            srv,
        })
    }

    fn create_cbuffer<T>(device: &ID3D11Device) -> Result<ID3D11Buffer, String> {
        let size = (size_of::<T>() + 15) & !15;
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: 0x10000, // D3D11_CPU_ACCESS_WRITE
            ..Default::default()
        };
        let mut buf: Option<ID3D11Buffer> = None;
        // SAFETY: valid buffer descriptor and out pointer.
        unsafe { device.CreateBuffer(&desc, None, Some(&raw mut buf)) }
            .map_err(|e| format!("CreateBuffer failed: {e}"))?;
        buf.ok_or_else(|| "CreateBuffer returned None".to_string())
    }

    fn write_cbuffer<T: Copy>(ctx: &ID3D11DeviceContext, buf: &ID3D11Buffer, value: &T) {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: dynamic buffer created with CPU_ACCESS_WRITE.
        if unsafe { ctx.Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped)) }.is_ok() {
            // SAFETY: mapped.pData has at least size_of::<T>() writable bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(value, mapped.pData.cast::<T>(), 1);
                ctx.Unmap(buf, 0);
            }
        }
    }

    fn wide_str(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn create_window() -> Result<HWND, String> {
        let class_name = wide_str("MaraProbeD3D11");
        let title = wide_str("probe-d3d11");
        // SAFETY: null requests current executable module handle.
        let hmodule = unsafe { GetModuleHandleW(PCWSTR(null())) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let hinstance = HINSTANCE(hmodule.0);

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        // SAFETY: class name pointer stays valid during registration.
        let _ = unsafe { RegisterClassW(&wc) };

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: WIDTH as i32,
            bottom: HEIGHT as i32,
        };
        let style = WS_OVERLAPPEDWINDOW;
        let ex_style = WS_EX_NOACTIVATE;
        // SAFETY: valid RECT pointer.
        let _ = unsafe { AdjustWindowRectEx(&raw mut rect, style, false, ex_style) };

        // SAFETY: class is registered and all string pointers are null-terminated.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                None,
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        // Show without stealing focus from the user's active window.
        // SAFETY: `hwnd` is a valid newly created window.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(hwnd)
    }

    impl D3dState {
        fn new(hwnd: HWND, single_thread: bool) -> Result<Self, String> {
            let mut flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT.0;
            if single_thread {
                flags |= D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS.0;
            }
            let levels = [D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            // SAFETY: valid parameters for D3D11CreateDevice.
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE(null_mut()),
                    D3D11_CREATE_DEVICE_FLAG(flags),
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&raw mut device),
                    None,
                    Some(&raw mut ctx),
                )
            }
            .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
            let device = device.ok_or("D3D11CreateDevice returned no device")?;
            let ctx = ctx.ok_or("D3D11CreateDevice returned no context")?;

            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|e| format!("cast IDXGIDevice failed: {e}"))?;
            // SAFETY: `dxgi_device` is valid.
            let adapter = unsafe { dxgi_device.GetAdapter() }
                .map_err(|e| format!("GetAdapter failed: {e}"))?;
            // SAFETY: `adapter` is valid.
            let adapter_desc =
                unsafe { adapter.GetDesc() }.map_err(|e| format!("GetDesc failed: {e}"))?;
            let desc_end = adapter_desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(adapter_desc.Description.len());
            let adapter_name = format!(
                "{} (D3D11{})",
                String::from_utf16_lossy(&adapter_desc.Description[..desc_end]),
                if single_thread { " single-thread" } else { "" }
            );
            // SAFETY: `adapter` is valid and has parent IDXGIFactory2.
            let factory: IDXGIFactory2 = unsafe { adapter.GetParent() }
                .map_err(|e| format!("GetParent(IDXGIFactory2) failed: {e}"))?;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: WIDTH,
                Height: HEIGHT,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                ..Default::default()
            };
            // SAFETY: `device` and `hwnd` are valid.
            let swapchain =
                unsafe { factory.CreateSwapChainForHwnd(&device, hwnd, &sc_desc, None, None) }
                    .map_err(|e| format!("CreateSwapChainForHwnd failed: {e}"))?;

            // SAFETY: buffer 0 exists on a newly created swapchain.
            let backbuffer: ID3D11Texture2D = unsafe { swapchain.GetBuffer(0) }
                .map_err(|e| format!("GetBuffer(0) failed: {e}"))?;
            let mut backbuffer_rtv: Option<ID3D11RenderTargetView> = None;
            // SAFETY: backbuffer supports RENDER_TARGET_OUTPUT.
            unsafe {
                device.CreateRenderTargetView(&backbuffer, None, Some(&raw mut backbuffer_rtv))
            }
            .map_err(|e| format!("CreateRenderTargetView(backbuffer) failed: {e}"))?;
            let backbuffer_rtv = backbuffer_rtv.ok_or("backbuffer RTV is None")?;

            let vs_blob = compile_shader("vs_fullscreen", "vs_5_0")?;
            let mut vs: Option<ID3D11VertexShader> = None;
            // SAFETY: valid compiled DXBC bytecode.
            unsafe { device.CreateVertexShader(blob_bytes(&vs_blob), None, Some(&raw mut vs)) }
                .map_err(|e| format!("CreateVertexShader failed: {e}"))?;
            let vs = vs.ok_or("CreateVertexShader returned None")?;

            let make_ps = |entry: &str| -> Result<ID3D11PixelShader, String> {
                let blob = compile_shader(entry, "ps_5_0")?;
                let mut ps: Option<ID3D11PixelShader> = None;
                // SAFETY: valid compiled DXBC bytecode.
                unsafe { device.CreatePixelShader(blob_bytes(&blob), None, Some(&raw mut ps)) }
                    .map_err(|e| format!("CreatePixelShader({entry}) failed: {e}"))?;
                ps.ok_or_else(|| format!("CreatePixelShader({entry}) returned None"))
            };

            let ps_scene = make_ps("ps_scene")?;
            let ps_down = make_ps("ps_downsample")?;
            let ps_up = make_ps("ps_upsample")?;
            let ps_composite = make_ps("ps_composite")?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            // SAFETY: valid sampler descriptor.
            unsafe { device.CreateSamplerState(&samp_desc, Some(&raw mut sampler)) }
                .map_err(|e| format!("CreateSamplerState failed: {e}"))?;
            let sampler = sampler.ok_or("CreateSamplerState returned None")?;

            let scene_cb = create_cbuffer::<SceneUniforms>(&device)?;
            let blur_cb = create_cbuffer::<BlurUniforms>(&device)?;

            let scene_target = create_target(&device, WIDTH, HEIGHT)?;
            let mut down_targets = Vec::with_capacity(BLUR_LEVELS);
            let (mut cw, mut ch) = (WIDTH, HEIGHT);
            let mut sizes = vec![(cw, ch)];
            for _ in 0..BLUR_LEVELS {
                cw = (cw / 2).max(1);
                ch = (ch / 2).max(1);
                sizes.push((cw, ch));
                down_targets.push(create_target(&device, cw, ch)?);
            }
            let mut up_targets = Vec::with_capacity(BLUR_LEVELS);
            for level in 0..BLUR_LEVELS {
                let (uw, uh) = sizes[BLUR_LEVELS - 1 - level];
                up_targets.push(create_target(&device, uw, uh)?);
            }

            Ok(Self {
                device,
                ctx,
                swapchain,
                backbuffer_rtv,
                adapter_name,
                vs,
                ps_scene,
                ps_down,
                ps_up,
                ps_composite,
                sampler,
                scene_cb,
                blur_cb,
                scene_target,
                down_targets,
                up_targets,
            })
        }

        fn set_viewport(&self, w: u32, h: u32) {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            // SAFETY: valid viewport array on active immediate context.
            unsafe { self.ctx.RSSetViewports(Some(&[vp])) };
        }

        fn render(&self, phase: f32) -> Result<(), String> {
            let blobs = scene::blobs(phase);
            let cards = scene::cards(phase);
            let mut u = SceneUniforms {
                resolution: [WIDTH as f32, HEIGHT as f32],
                phase,
                pad: 0.0,
                blobs: [[0.0; 4]; 3],
                blob_colors: [[0.0; 4]; 3],
                card_rects: [[0.0; 4]; 40],
                card_colors: [[0.0; 4]; 40],
            };
            for i in 0..3 {
                u.blobs[i] = [blobs[i].cx, blobs[i].cy, blobs[i].radius, 0.0];
                u.blob_colors[i] = blobs[i].color;
            }
            for i in 0..40 {
                u.card_rects[i] = [cards[i].x, cards[i].y, cards[i].w, cards[i].h];
                u.card_colors[i] = cards[i].color;
            }
            write_cbuffer(&self.ctx, &self.scene_cb, &u);

            // SAFETY: all COM interfaces bound below remain alive throughout `render`.
            unsafe {
                self.ctx
                    .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                self.ctx.VSSetShader(&self.vs, None);
                let samplers = [Some(self.sampler.clone())];
                self.ctx.PSSetSamplers(0, Some(&samplers));
                let cbs = [Some(self.scene_cb.clone()), Some(self.blur_cb.clone())];
                self.ctx.PSSetConstantBuffers(0, Some(&cbs));

                // Clear SRV slot before binding scene_target as RTV.
                let null_srv: [Option<ID3D11ShaderResourceView>; 1] = [None];
                self.ctx.PSSetShaderResources(0, Some(&null_srv));
                self.ctx
                    .OMSetRenderTargets(Some(&[Some(self.scene_target.rtv.clone())]), None);
                self.set_viewport(self.scene_target.width, self.scene_target.height);
                self.ctx.PSSetShader(&self.ps_scene, None);
                self.ctx.Draw(3, 0);

                // Downsample chain.
                self.ctx.PSSetShader(&self.ps_down, None);
                for i in 0..BLUR_LEVELS {
                    let src = if i == 0 {
                        &self.scene_target
                    } else {
                        &self.down_targets[i - 1]
                    };
                    let dst = &self.down_targets[i];
                    let bu = BlurUniforms {
                        texel: [1.0 / src.width as f32, 1.0 / src.height as f32],
                        offset: 2.0,
                        pad: 0.0,
                    };
                    write_cbuffer(&self.ctx, &self.blur_cb, &bu);
                    self.ctx.PSSetShaderResources(0, Some(&null_srv));
                    self.ctx
                        .OMSetRenderTargets(Some(&[Some(dst.rtv.clone())]), None);
                    self.set_viewport(dst.width, dst.height);
                    self.ctx
                        .PSSetShaderResources(0, Some(&[Some(src.srv.clone())]));
                    self.ctx.Draw(3, 0);
                }

                // Upsample chain.
                self.ctx.PSSetShader(&self.ps_up, None);
                for i in 0..BLUR_LEVELS {
                    let src = if i == 0 {
                        &self.down_targets[BLUR_LEVELS - 1]
                    } else {
                        &self.up_targets[i - 1]
                    };
                    let dst = &self.up_targets[i];
                    let bu = BlurUniforms {
                        texel: [1.0 / src.width as f32, 1.0 / src.height as f32],
                        offset: 1.5,
                        pad: 0.0,
                    };
                    write_cbuffer(&self.ctx, &self.blur_cb, &bu);
                    self.ctx.PSSetShaderResources(0, Some(&null_srv));
                    self.ctx
                        .OMSetRenderTargets(Some(&[Some(dst.rtv.clone())]), None);
                    self.set_viewport(dst.width, dst.height);
                    self.ctx
                        .PSSetShaderResources(0, Some(&[Some(src.srv.clone())]));
                    self.ctx.Draw(3, 0);
                }

                // Composite onto flip-model backbuffer.
                let final_blur = &self.up_targets[BLUR_LEVELS - 1];
                self.ctx.PSSetShaderResources(0, Some(&null_srv));
                self.ctx
                    .OMSetRenderTargets(Some(&[Some(self.backbuffer_rtv.clone())]), None);
                self.set_viewport(WIDTH, HEIGHT);
                self.ctx.PSSetShader(&self.ps_composite, None);
                self.ctx
                    .PSSetShaderResources(0, Some(&[Some(final_blur.srv.clone())]));
                self.ctx.Draw(3, 0);

                // Unbind SRV so next frame can write to it cleanly.
                self.ctx.PSSetShaderResources(0, Some(&null_srv));
                self.swapchain
                    .Present(0, DXGI_PRESENT(0))
                    .ok()
                    .map_err(|e| format!("Present failed: {e}"))?;
            }
            let _ = &self.device;
            Ok(())
        }
    }

    pub fn run() -> Result<(), String> {
        let start = Instant::now();
        let args = ProbeArgs::parse()?;
        let hwnd = create_window()?;
        let d3d = D3dState::new(hwnd, args.single_thread)?;

        let mut first_pixel_ms = 0.0_f64;
        let total_frames = if args.no_anim { 1 } else { args.frames + 1 };
        let mut samples = Vec::with_capacity(if args.no_anim {
            0
        } else {
            args.frames as usize
        });

        let mut msg = MSG::default();
        for frame_idx in 0..total_frames {
            // Drain pending OS messages without blocking during animation.
            // SAFETY: valid MSG local pointer.
            while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: standard Win32 message dispatch.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let t0 = Instant::now();
            d3d.render(scene::frame_phase(frame_idx, args.no_anim))?;
            let dt = elapsed_ms(t0);
            if frame_idx == 0 {
                first_pixel_ms = elapsed_ms(start);
            } else if !args.no_anim {
                samples.push(dt);
            }
        }

        // Idle period: sleep in GetMessageW until a one-shot timer fires.
        let idle_cpu_start = metrics::process_cpu_ms();
        if args.idle_secs > 0 {
            let ms = (args.idle_secs.saturating_mul(1000)).min(u32::MAX as u64) as u32;
            // SAFETY: `hwnd` is valid; timer fires WM_TIMER after `ms`.
            unsafe { SetTimer(Some(hwnd), IDLE_TIMER_ID, ms, None) };
            // SAFETY: blocks in the OS message queue with 0% CPU until WM_TIMER arrives.
            while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.as_bool() {
                if msg.message == WM_TIMER && msg.wParam.0 == IDLE_TIMER_ID {
                    // SAFETY: cancels our timer once fired.
                    let _ = unsafe { KillTimer(Some(hwnd), IDLE_TIMER_ID) };
                    break;
                }
                // SAFETY: standard Win32 message dispatch.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let idle_cpu_ms = (metrics::process_cpu_ms() - idle_cpu_start).max(0.0);

        let probe_name = if args.single_thread {
            "probe-d3d11-single-thread"
        } else {
            "probe-d3d11"
        };
        let report = build_report(
            probe_name,
            &d3d.adapter_name,
            &args,
            first_pixel_ms,
            &samples,
            idle_cpu_ms,
            "",
        );
        println!("{}", report.to_json_line());
        // SAFETY: clean teardown of our probe window.
        let _ = unsafe { DestroyWindow(hwnd) };
        Ok(())
    }
}

#[cfg(windows)]
fn main() {
    if let Err(e) = win_app::run() {
        eprintln!("probe-d3d11 error: {e}");
        std::process::exit(1);
    }
}
