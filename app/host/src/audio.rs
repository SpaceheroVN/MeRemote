//! Thu âm thanh hệ thống Windows theo thời gian thực bằng WASAPI Loopback.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::mpsc;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;

/// Định dạng gói nhị phân `/ws/audio`:
/// `[sample_rate: u32 LE][channels: u16 LE][flags: u16 LE][pcm_i16_le...]`
fn encode_audio_packet(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(8 + samples.len() * 2);
    pkt.extend_from_slice(&sample_rate.to_le_bytes());
    pkt.extend_from_slice(&channels.to_le_bytes());
    pkt.extend_from_slice(&0u16.to_le_bytes());
    for &s in samples {
        pkt.extend_from_slice(&s.to_le_bytes());
    }
    pkt
}

#[derive(Clone, Copy)]
enum SampleFmt {
    Float32,
    Int16,
}

unsafe fn detect_format(wf: *const WAVEFORMATEX) -> Option<(u32, u16, SampleFmt)> {
    let base = &*wf;
    let rate = base.nSamplesPerSec;
    let ch = base.nChannels.max(1);
    let tag = base.wFormatTag;

    if tag == WAVE_FORMAT_IEEE_FLOAT as u16 && base.wBitsPerSample == 32 {
        return Some((rate, ch, SampleFmt::Float32));
    }
    if tag == WAVE_FORMAT_PCM as u16 && base.wBitsPerSample == 16 {
        return Some((rate, ch, SampleFmt::Int16));
    }
    if tag == WAVE_FORMAT_EXTENSIBLE_TAG && base.cbSize >= 22 {
        let ext = &*wf.cast::<WAVEFORMATEXTENSIBLE>();
        let sub_data1 = ext.SubFormat.data1;
        if sub_data1 == 0x0000_0003 && base.wBitsPerSample == 32 {
            return Some((rate, ch, SampleFmt::Float32));
        }
        if sub_data1 == 0x0000_0001 && base.wBitsPerSample == 16 {
            return Some((rate, ch, SampleFmt::Int16));
        }
    }
    None
}

fn float_to_i16(v: f32) -> i16 {
    let c = v.clamp(-1.0, 1.0);
    (c * 32767.0) as i16
}

fn resample_and_pack(
    src_frames: &[f32],
    src_ch: usize,
    src_rate: u32,
    dst_ch: usize,
    dst_rate: u32,
    out: &mut Vec<i16>,
) {
    let num_in = src_frames.len() / src_ch.max(1);
    if num_in == 0 {
        return;
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let num_out = ((num_in as f64) / ratio).max(1.0) as usize;
    out.clear();
    out.reserve(num_out * dst_ch);

    for i in 0..num_out {
        let pos = (i as f64) * ratio;
        let idx0 = (pos as usize).min(num_in - 1);
        let idx1 = (idx0 + 1).min(num_in - 1);
        let frac = (pos - idx0 as f64) as f32;

        if dst_ch == 1 {
            let mut sum0 = 0.0f32;
            let mut sum1 = 0.0f32;
            for c in 0..src_ch {
                sum0 += src_frames[idx0 * src_ch + c];
                sum1 += src_frames[idx1 * src_ch + c];
            }
            let inv = 1.0 / (src_ch as f32);
            let s = (sum0 * inv) * (1.0 - frac) + (sum1 * inv) * frac;
            out.push(float_to_i16(s));
        } else {
            let l0 = src_frames[idx0 * src_ch];
            let r0 = if src_ch > 1 {
                src_frames[idx0 * src_ch + 1]
            } else {
                l0
            };
            let l1 = src_frames[idx1 * src_ch];
            let r1 = if src_ch > 1 {
                src_frames[idx1 * src_ch + 1]
            } else {
                l1
            };
            out.push(float_to_i16(l0 * (1.0 - frac) + l1 * frac));
            out.push(float_to_i16(r0 * (1.0 - frac) + r1 * frac));
        }
    }
}

/// Khởi chạy luồng thu WASAPI Loopback gửi các gói PCM16 về `tx`.
pub fn spawn_loopback_capture(
    target_rate: u32,
    target_channels: u16,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<Vec<u8>>,
) -> std::thread::JoinHandle<()> {
    let dst_rate = target_rate.clamp(16000, 48000);
    let dst_ch = if target_channels <= 1 { 1u16 } else { 2u16 };

    std::thread::spawn(move || unsafe {
        let co_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_init = co_hr.is_ok();

        let result = run_capture_loop(dst_rate, dst_ch, &stop, &tx);
        let _ = result;

        if did_init {
            CoUninitialize();
        }
    })
}

unsafe fn run_capture_loop(
    dst_rate: u32,
    dst_ch: u16,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Vec<u8>>,
) -> windows::core::Result<()> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let mix_fmt_ptr = audio_client.GetMixFormat()?;

    let Some((src_rate, src_ch, fmt)) = detect_format(mix_fmt_ptr) else {
        CoTaskMemFree(Some(mix_fmt_ptr.cast()));
        return Ok(());
    };

    // Bộ đệm 40ms (đơn vị 100ns) cho độ trễ thấp
    let hns_buffer_duration: i64 = 400_000;
    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        hns_buffer_duration,
        0,
        mix_fmt_ptr,
        None,
    );
    CoTaskMemFree(Some(mix_fmt_ptr.cast()));
    init_res?;

    let capture_client: IAudioCaptureClient = audio_client.GetService()?;
    audio_client.Start()?;

    let mut f32_buf: Vec<f32> = Vec::with_capacity(4096);
    let mut i16_buf: Vec<i16> = Vec::with_capacity(4096);
    let mut accum_i16: Vec<i16> = Vec::with_capacity(4096);
    // Gom mỗi gói ~20ms để giảm overhead khung WebSocket mà vẫn siêu mượt
    let chunk_samples = (dst_rate as usize * dst_ch as usize) / 50;
    let mut silence_packets = 0u32;

    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(8));
        loop {
            let packet_len = match capture_client.GetNextPacketSize() {
                Ok(n) => n,
                Err(_) => {
                    let _ = audio_client.Stop();
                    return Ok(());
                }
            };
            if packet_len == 0 {
                break;
            }

            let mut data_ptr = std::ptr::null_mut();
            let mut frames_avail = 0u32;
            let mut flags = 0u32;
            if capture_client
                .GetBuffer(&mut data_ptr, &mut frames_avail, &mut flags, None, None)
                .is_err()
            {
                break;
            }

            let total_samples = (frames_avail as usize) * (src_ch as usize);
            let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();

            f32_buf.clear();
            if is_silent {
                silence_packets += 1;
                if silence_packets <= 3 {
                    f32_buf.resize(total_samples, 0.0);
                }
            } else {
                silence_packets = 0;
                match fmt {
                    SampleFmt::Float32 => {
                        let slice = std::slice::from_raw_parts(data_ptr.cast::<f32>(), total_samples);
                        f32_buf.extend_from_slice(slice);
                    }
                    SampleFmt::Int16 => {
                        let slice = std::slice::from_raw_parts(data_ptr.cast::<i16>(), total_samples);
                        f32_buf.extend(slice.iter().map(|&s| (s as f32) / 32768.0));
                    }
                }
            }

            let _ = capture_client.ReleaseBuffer(frames_avail);

            if !f32_buf.is_empty() {
                resample_and_pack(
                    &f32_buf,
                    src_ch as usize,
                    src_rate,
                    dst_ch as usize,
                    dst_rate,
                    &mut i16_buf,
                );
                accum_i16.extend_from_slice(&i16_buf);
                while accum_i16.len() >= chunk_samples {
                    let pkt = encode_audio_packet(dst_rate, dst_ch, &accum_i16[..chunk_samples]);
                    accum_i16.drain(..chunk_samples);
                    // Nếu kênh đang đầy, bỏ gói cũ hơn/hiện tại thay vì chặn luồng audio
                    if tx.try_send(pkt).is_err() && tx.is_closed() {
                        let _ = audio_client.Stop();
                        return Ok(());
                    }
                }
            }
        }
    }

    let _ = audio_client.Stop();
    Ok(())
}
