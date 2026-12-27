//! Listens through WASAPI loopback.

use super::{analyse, Levels, BANDS, FRAME, N};
use crate::sources::mixer::process;
use crate::sources::{post, Event};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::{implement, Error, Interface, Ref, Result, HRESULT};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;

impl Levels {
    pub fn start() -> Self {
        let me = Self::default();
        let shared = me.clone();
        crate::sources::work("levels", move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            loop {
                let (app, wake) = &*shared.0;
                let app = wake.wait_while(app.lock().unwrap(), |app| app.is_none()).unwrap().clone();
                let app = app.unwrap_or_default();
                // Without a match, or if Windows refuses, use everything
                // the PC plays.
                let own = process(&app).and_then(|(pid, _)| one(pid).ok());
                let whole = own.is_none();
                if own.map_or_else(all, Ok).and_then(|input| capture(&shared, &app, input, whole)).is_err() {
                    // No output device, or it just went away.
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        });
        me
    }
}

struct Input {
    client: IAudioClient,
    channels: usize,
    rate: f32,
}

/// Everything the default output plays.
fn all() -> Result<Input> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let (channels, rate) = ((*format).nChannels as usize, (*format).nSamplesPerSec as f32);
        // The shared mix is always 32-bit float.
        let ready = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 1_000_000, 0, format, None,
        );
        CoTaskMemFree(Some(format as _));
        ready?;
        Ok(Input { client, channels, rate })
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// Only what `pid` and its children play. Needs Windows build 20348.
fn one(pid: u32) -> Result<Input> {
    /// A variant holding a blob, laid out by hand so nothing tries to free it.
    #[repr(C)]
    struct Blob {
        kind: u16,
        unused: [u16; 3],
        size: u32,
        data: *const AUDIOCLIENT_ACTIVATION_PARAMS,
    }
    unsafe {
        let params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        const VT_BLOB: u16 = 65;
        let blob = Blob { kind: VT_BLOB, unused: [0; 3], size: size_of_val(&params) as u32, data: &params };
        let (send, receive) = channel();
        let ready: IActivateAudioInterfaceCompletionHandler = Ready(send).into();
        let work = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID,
            Some(&blob as *const Blob as *const PROPVARIANT), &ready,
        )?;
        let _ = receive.recv_timeout(Duration::from_secs(2));
        let (mut result, mut client) = (HRESULT(0), None);
        work.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        let client: IAudioClient = client.ok_or_else(Error::empty)?.cast()?;
        const FLOAT: u16 = 3;
        let format = WAVEFORMATEX {
            wFormatTag: FLOAT, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 48_000 * 8,
            nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0,
        };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 1_000_000, 0, &format, None,
        )?;
        Ok(Input { client, channels: 2, rate: 48_000.0 })
    }
}

/// Returns when another app is wanted, or after a silence so a new output or
/// process is picked up.
fn capture(shared: &Levels, app: &str, Input { client, channels, rate }: Input, whole: bool) -> Result<()> {
    unsafe {
        let reader: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let mut ring = [0f32; N];
        let mut shown = [0f32; BANDS];
        let mut peak = 0f32;
        let (mut quiet, mut age, mut starved) = (0, 0, 0);
        while shared.wants(app) && quiet < 90 {
            std::thread::sleep(FRAME);
            age += 1;
            // The app may have started its own stream by now.
            if whole && age % 90 == 0 && process(app).is_some() {
                break;
            }
            starved += 1;
            while reader.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                starved = 0;
                let count = frames as usize;
                let keep = count.min(N);
                ring.copy_within(keep.., 0);
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let samples = data as *const f32;
                for i in 0..keep {
                    let at = (count - keep + i) * channels;
                    ring[N - keep + i] = if silent { 0.0 } else { *samples.add(at) };
                }
                reader.ReleaseBuffer(frames)?;
            }
            // A silent app may send nothing at all.
            if starved == 4 {
                ring = [0.0; N];
            }
            let bands = analyse(&ring, rate);
            let loudest = bands.iter().copied().fold(0.0, f32::max);
            quiet = if loudest < 1e-6 { quiet + 1 } else { 0 };
            // Follow the song's own loudness so quiet tracks still move.
            peak = (peak * 0.99).max(loudest).max(0.0003);
            for (now, new) in shown.iter_mut().zip(bands) {
                let new = (new / peak).sqrt().min(1.0);
                *now = if new > *now { new } else { *now * 0.78 + new * 0.22 };
            }
            post(Event::Levels(shown));
        }
        client.Stop()
    }
}
