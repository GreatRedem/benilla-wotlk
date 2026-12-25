//! In place of cpal: the page's one way to sound. Its own needs a window of a page, and the client
//! runs in a worker, so the samples go out through `web/page/sys.js`: it calls [`benilla_sound`]
//! for each buffer, some way ahead of what is heard, and hands it to the page's audio thread.
//!
//! What the client calls is here, by cpal's own names, and nothing else.

use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

pub use dasp_sample::{FromSample, Sample, I24};

#[link(wasm_import_module = "benilla_sys")]
extern "C" {
    /// The rate the page's sound runs at, or 0 where it has none.
    fn sound_rate() -> u32;
    /// Whether buffers are to be asked for.
    fn sound_play(on: u32);
}

const CHANNELS: u16 = 2;

pub trait SizedSample: Sample {
    const FORMAT: SampleFormat;
}

macro_rules! samples {
    ($($name:ident $kind:ty),*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum SampleFormat { $($name),* }
        $(impl SizedSample for $kind {
            const FORMAT: SampleFormat = SampleFormat::$name;
        })*
    };
}

samples!(I8 i8, I16 i16, I24 I24, I32 i32, I64 i64, U8 u8, U16 u16, U32 u32, U64 u64, F32 f32, F64 f64);

impl fmt::Display for SampleFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Why something could not be had: one type for all of cpal's, as only its text is read.
#[derive(Debug)]
pub struct Refused(&'static str);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

#[derive(Debug)]
pub enum StreamError {
    DeviceNotAvailable,
    StreamInvalidated,
    BufferUnderrun,
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(());

pub struct DeviceDescription(());

impl DeviceDescription {
    pub fn name(&self) -> &str {
        "Browser"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportedBufferSize {
    Range { min: u32, max: u32 },
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferSize {
    Default,
    Fixed(u32),
}

#[derive(Clone, Debug)]
pub struct StreamConfig {
    pub channels: u16,
    pub sample_rate: u32,
    pub buffer_size: BufferSize,
}

#[derive(Clone, Debug)]
pub struct SupportedStreamConfig {
    rate: u32,
    size: SupportedBufferSize,
}

impl SupportedStreamConfig {
    pub fn channels(&self) -> u16 {
        CHANNELS
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn sample_format(&self) -> SampleFormat {
        SampleFormat::F32
    }

    pub fn buffer_size(&self) -> &SupportedBufferSize {
        &self.size
    }

    pub fn config(&self) -> StreamConfig {
        StreamConfig {
            channels: CHANNELS,
            sample_rate: self.rate,
            buffer_size: BufferSize::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamInstant(Duration);

impl StreamInstant {
    pub fn duration_since(&self, earlier: &Self) -> Option<Duration> {
        self.0.checked_sub(earlier.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OutputStreamTimestamp {
    pub callback: StreamInstant,
    pub playback: StreamInstant,
}

pub struct OutputCallbackInfo(OutputStreamTimestamp);

impl OutputCallbackInfo {
    pub fn timestamp(&self) -> OutputStreamTimestamp {
        self.0
    }
}

pub struct Host(());

#[derive(Clone)]
pub struct Device {
    rate: u32,
}

pub fn default_host() -> Host {
    Host(())
}

type Fill = Box<dyn FnMut(&mut [f32], &OutputCallbackInfo) + Send>;

/// What fills a buffer, while a stream is open.
static FILL: Mutex<Option<Fill>> = Mutex::new(None);

pub struct Stream(());

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: a call to the page with a number.
        unsafe { sound_play(0) };
        // Let go of outside the lock: what it owns is handed back as it drops.
        let fill = FILL.lock().unwrap_or_else(|held| held.into_inner()).take();
        drop(fill);
    }
}

/// Fills one buffer of `frames` stereo frames, which will be heard in `ahead` milliseconds. Called
/// by the page, between the client's frames.
///
/// # Safety
/// `out` must hold twice `frames` numbers.
#[no_mangle]
pub unsafe extern "C" fn benilla_sound(out: *mut f32, frames: u32, ahead: f64) {
    let out = std::slice::from_raw_parts_mut(out, frames as usize * usize::from(CHANNELS));
    let info = OutputCallbackInfo(OutputStreamTimestamp {
        callback: StreamInstant(Duration::ZERO),
        playback: StreamInstant(Duration::from_secs_f64((ahead / 1000.0).max(0.0))),
    });
    match FILL
        .lock()
        .unwrap_or_else(|held| held.into_inner())
        .as_mut()
    {
        Some(fill) => fill(out, &info),
        None => out.fill(0.0),
    }
}

/// Room for one buffer, for the page to have filled.
#[no_mangle]
pub extern "C" fn benilla_sound_room(frames: u32) -> *mut f32 {
    vec![0f32; frames as usize * usize::from(CHANNELS)]
        .leak()
        .as_mut_ptr()
}

pub mod traits {
    use super::*;

    pub trait HostTrait {
        fn default_output_device(&self) -> Option<Device>;
        fn output_devices(&self) -> Result<std::option::IntoIter<Device>, Refused>;
    }

    impl HostTrait for Host {
        fn default_output_device(&self) -> Option<Device> {
            // SAFETY: a call to the page with nothing in it.
            let rate = unsafe { sound_rate() };
            (rate > 0).then_some(Device { rate })
        }

        fn output_devices(&self) -> Result<std::option::IntoIter<Device>, Refused> {
            Ok(self.default_output_device().into_iter())
        }
    }

    pub trait DeviceTrait {
        fn description(&self) -> Result<DeviceDescription, Refused>;
        fn id(&self) -> Result<DeviceId, Refused>;
        fn default_output_config(&self) -> Result<SupportedStreamConfig, Refused>;
        fn build_output_stream<T, D, E>(
            &self,
            config: &StreamConfig,
            data: D,
            error: E,
            timeout: Option<Duration>,
        ) -> Result<Stream, Refused>
        where
            T: SizedSample,
            D: FnMut(&mut [T], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static;
    }

    impl DeviceTrait for Device {
        fn description(&self) -> Result<DeviceDescription, Refused> {
            Ok(DeviceDescription(()))
        }

        fn id(&self) -> Result<DeviceId, Refused> {
            Ok(DeviceId(()))
        }

        fn default_output_config(&self) -> Result<SupportedStreamConfig, Refused> {
            Ok(SupportedStreamConfig {
                rate: self.rate,
                size: SupportedBufferSize::Range {
                    min: 128,
                    max: 8192,
                },
            })
        }

        fn build_output_stream<T, D, E>(
            &self,
            _: &StreamConfig,
            mut data: D,
            _: E,
            _: Option<Duration>,
        ) -> Result<Stream, Refused>
        where
            T: SizedSample,
            D: FnMut(&mut [T], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static,
        {
            if T::FORMAT != SampleFormat::F32 {
                return Err(Refused("the page's sound is in 32-bit floats"));
            }
            let fill: Fill = Box::new(move |out, info| {
                // SAFETY: `T` is `f32`, by its own word just above.
                let out =
                    unsafe { std::slice::from_raw_parts_mut(out.as_mut_ptr().cast(), out.len()) };
                data(out, info);
            });
            *FILL.lock().unwrap_or_else(|held| held.into_inner()) = Some(fill);
            Ok(Stream(()))
        }
    }

    pub trait StreamTrait {
        fn play(&self) -> Result<(), Refused>;
        fn pause(&self) -> Result<(), Refused>;
    }

    impl StreamTrait for Stream {
        fn play(&self) -> Result<(), Refused> {
            // SAFETY: a call to the page with a number.
            unsafe { sound_play(1) };
            Ok(())
        }

        fn pause(&self) -> Result<(), Refused> {
            // SAFETY: as above.
            unsafe { sound_play(0) };
            Ok(())
        }
    }
}
