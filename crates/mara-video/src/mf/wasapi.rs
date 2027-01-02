//! Shared-mode audio, refilled by the worker whenever half of the buffer has
//! played. All methods run in the worker's MTA. They own a single rendering
//! client and never change endpoint settings.

use std::mem::size_of;
use std::time::Duration;

use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::MFAudioFormat_Float;
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Long enough for a slow picture on the worker or a busy system, in 100 ns.
const BUFFER: i64 = 2_000_000;

#[derive(Debug)]
pub(super) struct OpenError(&'static str, windows::core::Error);

impl std::fmt::Display for OpenError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}: {}", self.0, self.1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Format {
    pub(super) rate: u32,
    pub(super) channels: usize,
    pub(super) mask: u32,
}

pub(super) struct Output {
    render: IAudioRenderClient,
    clock: IAudioClock,
    volume: IAudioStreamVolume,
    client: IAudioClient,
    frequency: u64,
    qpc_frequency: i64,
    format: Format,
    capacity: u32,
    pub(super) started: bool,
    silent: bool,
    /// Frames written since the last reset. The endpoint clock may advance
    /// through silence after an underrun. Cap it at the submitted media.
    written: u64,
}

impl Output {
    pub(super) fn open(format: Format, gain: f32, muted: bool) -> Result<Option<Self>, OpenError> {
        let test_sink = std::env::var_os("MARA_VIDEO_AUDIO_SINK");
        if test_sink
            .as_deref()
            .is_some_and(|sink| sink == "fakesink" || sink == "none")
        {
            return Ok(None);
        }
        let silent = test_sink.as_deref().is_some_and(|sink| sink == "silent");
        let mut qpc_frequency = 0;
        let mut wf = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: 0xfffe, // WAVE_FORMAT_EXTENSIBLE
                nChannels: format.channels as u16,
                nSamplesPerSec: format.rate,
                nAvgBytesPerSec: format.rate * (format.channels * size_of::<f32>()) as u32,
                nBlockAlign: (format.channels * size_of::<f32>()) as u16,
                wBitsPerSample: 32,
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: 32,
            },
            dwChannelMask: format.mask,
            SubFormat: MFAudioFormat_Float,
        };
        if format.channels <= 2 && format.mask == 0 {
            wf.Format.wFormatTag = 3; // WAVE_FORMAT_IEEE_FLOAT
            wf.Format.cbSize = 0;
        }
        // SAFETY: COM is initialized on the playback worker, and the stream
        // copies the wave format.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|error| OpenError("create endpoint enumerator", error))?;
            let endpoint = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .map_err(|error| OpenError("find default endpoint", error))?;
            let client: IAudioClient = endpoint
                .Activate(CLSCTX_ALL, None)
                .map_err(|error| OpenError("activate endpoint", error))?;
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                        | AUDCLNT_STREAMFLAGS_NOPERSIST,
                    BUFFER,
                    0,
                    &wf.Format,
                    None,
                )
                .map_err(|error| OpenError("initialize stream", error))?;
            let clock: IAudioClock = client
                .GetService()
                .map_err(|error| OpenError("get stream clock", error))?;
            let frequency = clock
                .GetFrequency()
                .map_err(|error| OpenError("get stream frequency", error))?;
            QueryPerformanceFrequency(&mut qpc_frequency)
                .map_err(|error| OpenError("read performance counter frequency", error))?;
            if frequency == 0 || qpc_frequency <= 0 {
                return Err(OpenError(
                    "validate stream clock frequency",
                    E_INVALIDARG.into(),
                ));
            }
            let output = Self {
                render: client
                    .GetService()
                    .map_err(|error| OpenError("get render buffer", error))?,
                volume: client
                    .GetService()
                    .map_err(|error| OpenError("get stream volume", error))?,
                capacity: client
                    .GetBufferSize()
                    .map_err(|error| OpenError("get buffer size", error))?,
                clock,
                client,
                frequency,
                qpc_frequency,
                format,
                started: false,
                silent,
                written: 0,
            };
            output
                .gain(gain, muted)
                .map_err(|error| OpenError("set initial stream volume", error))?;
            Ok(Some(output))
        }
    }

    pub(super) fn gain(&self, volume: f32, muted: bool) -> windows::core::Result<()> {
        let gain = if self.silent || muted { 0.0 } else { volume };
        // SAFETY: query this interface's channel count. With auto conversion
        // the volume service can have the endpoint layout, not our PCM layout.
        unsafe {
            let channels = self.volume.GetChannelCount()? as usize;
            if !(1..=32).contains(&channels) {
                return Err(E_INVALIDARG.into());
            }
            self.volume.SetAllVolumes(&[gain; 32][..channels])
        }
    }

    pub(super) fn frames(&self) -> windows::core::Result<(u32, u32)> {
        // SAFETY: live, initialized client, called only on its worker.
        let padded = unsafe { self.client.GetCurrentPadding() }?;
        Ok((padded, self.capacity.saturating_sub(padded)))
    }

    pub(super) fn capacity(&self) -> u32 {
        self.capacity
    }

    pub(super) fn submitted(&self) -> u64 {
        self.written
    }

    pub(super) fn position(&self) -> windows::core::Result<Duration> {
        let (mut played, mut sampled, mut qpc) = (0, 0, 0);
        // SAFETY: live clock and QPC out pointers. WASAPI supplies the QPC
        // timestamp of the sample in 100-ns units, regardless of frequency.
        unsafe {
            self.clock.GetPosition(&mut played, Some(&mut sampled))?;
            QueryPerformanceCounter(&mut qpc)?;
        }
        let measured = Duration::from_secs_f64(played as f64 / self.frequency as f64);
        let mut position = measured;
        if self.started && played > 0 && sampled > 0 {
            let sampled = Duration::from_nanos(sampled.saturating_mul(100));
            let now = Duration::from_secs_f64(qpc.max(0) as f64 / self.qpc_frequency as f64);
            position += now.saturating_sub(sampled).min(Duration::from_millis(20));
        }
        Ok(position.min(self.time(self.written)))
    }

    /// What the device has yet to play, including sound that already left the buffer.
    pub(super) fn unplayed(&self) -> windows::core::Result<Duration> {
        Ok(self.time(self.written).saturating_sub(self.position()?))
    }

    pub(super) fn time(&self, frames: u64) -> Duration {
        Duration::from_secs_f64(frames as f64 / f64::from(self.format.rate))
    }

    pub(super) fn write(&mut self, data: &[f32]) -> windows::core::Result<()> {
        let count = (data.len() / self.format.channels) as u32;
        if count == 0 {
            return Ok(());
        }
        // SAFETY: caller limits frames to the free space. We write the exact
        // byte count requested or ask WASAPI to fill silence, then release on
        // the same thread before making further calls on the client.
        unsafe {
            let dest = self.render.GetBuffer(count)?;
            let flags = if self.silent {
                AUDCLNT_BUFFERFLAGS_SILENT.0 as u32
            } else if dest.is_null() {
                let _ = self.render.ReleaseBuffer(0, 0);
                return Err(E_POINTER.into());
            } else {
                std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), dest, size_of_val(data));
                0
            };
            self.render.ReleaseBuffer(count, flags)?;
        }
        self.written += u64::from(count);
        Ok(())
    }

    pub(super) fn start(&mut self) -> windows::core::Result<()> {
        if !self.started {
            // SAFETY: an initialized client on its own worker.
            unsafe { self.client.Start()? };
            self.started = true;
        }
        Ok(())
    }

    pub(super) fn stop(&mut self) -> windows::core::Result<()> {
        if self.started {
            // SAFETY: the render buffer has already been released.
            unsafe { self.client.Stop()? };
            self.started = false;
        }
        Ok(())
    }

    pub(super) fn reset(&mut self) -> windows::core::Result<()> {
        self.stop()?;
        // SAFETY: Reset is valid only on a stopped client without a pending buffer.
        unsafe { self.client.Reset()? };
        self.written = 0;
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mf::api::Apartment;

    #[test]
    fn a_muted_stream_is_silent_before_it_starts() {
        let _apartment = Apartment::enter().expect("COM");
        let format = Format {
            rate: 48_000,
            channels: 2,
            mask: 0,
        };
        for (volume, muted) in [(0.0, false), (0.7, true)] {
            match Output::open(format, volume, muted) {
                Ok(Some(output)) => {
                    let mut gains = [1.0; 32];
                    // SAFETY: a live interface, and the slice has one value per channel.
                    let gains = unsafe {
                        let count = output.volume.GetChannelCount().expect("channels") as usize;
                        output
                            .volume
                            .GetAllVolumes(&mut gains[..count])
                            .expect("volumes");
                        &gains[..count]
                    };
                    assert!(
                        !output.started && gains.iter().all(|gain| *gain == 0.0),
                        "{gains:?}"
                    );
                }
                Ok(None) => eprintln!("skipped: the sink is not a device"),
                Err(error) => eprintln!("skipped: {error}"),
            }
        }
    }
}
