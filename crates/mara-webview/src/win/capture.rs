use mara_scene::{Image, ImageId};
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::Win32::{
    Foundation::HGLOBAL,
    System::Com::{
        IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
        StructuredStorage::CreateStreamOnHGlobal,
    },
};

pub(super) fn capture(
    web: &ICoreWebView2,
    id: ImageId,
    revision: u64,
    done: impl FnOnce(Option<Image>) + 'static,
) {
    // SAFETY: COM is initialized on the controller's STA. The stream owns its global memory.
    let Ok(stream) = (unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }) else {
        done(None);
        return;
    };
    let buffer = stream.clone();
    let callback = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let image = result.ok().and_then(|_| decode(&buffer, id, revision));
        done(image);
        Ok(())
    }));
    // SAFETY: both interfaces are live on this thread. WebView2 takes references for the operation.
    let _ = unsafe {
        web.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &callback,
        )
    };
}

fn decode(stream: &IStream, id: ImageId, revision: u64) -> Option<Image> {
    let mut stat = STATSTG::default();
    // SAFETY: the stream is on its STA, with valid output storage. NONAME forbids allocating a name.
    unsafe { stream.Stat(&mut stat, STATFLAG_NONAME).ok()? };
    let size = usize::try_from(stat.cbSize).ok()?;
    if size > 16 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0_u8; size];
    let mut read = 0;
    // SAFETY: data has room for size bytes and the read count has valid storage.
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        stream
            .Read(data.as_mut_ptr().cast(), size as u32, Some(&mut read))
            .ok()
            .ok()?;
    }
    data.truncate(read as usize);
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    decoder.set_limits(png::Limits {
        bytes: 32 * 1024 * 1024,
    });
    let mut reader = decoder.read_info().ok()?;
    let size = reader.output_buffer_size()?;
    if size > 32 * 1024 * 1024 {
        return None;
    }
    let mut bytes = vec![0; size];
    let info = reader.next_frame(&mut bytes).ok()?;
    let bytes = &bytes[..info.buffer_size()];
    let pixels: Vec<u32> = match info.color_type {
        png::ColorType::Rgba => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| mara_types::Color::rgba8(p[0], p[1], p[2], p[3]).to_premul_bgra8())
            .collect(),
        png::ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| u32::from_be_bytes([255, p[0], p[1], p[2]]))
            .collect(),
        _ => return None,
    };
    Some(Image::new(id, (info.width, info.height), revision, pixels))
}
