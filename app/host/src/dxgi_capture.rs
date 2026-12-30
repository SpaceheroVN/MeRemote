//! Thu hình màn hình tốc độ cao bằng DXGI Desktop Duplication (tự động dự phòng sang GDI BitBlt).

use crate::win_input::ScreenCapturer as GdiCapturer;
use jpeg_encoder::{ColorType as JpegColorType, Encoder as JpegEncoder, SamplingFactor};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, DXGI_ERROR_ACCESS_LOST,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

enum CaptureOutcome {
    Frame(Vec<u8>),
    Unchanged,
    NeedsReset,
    Error,
}

struct DxgiCapturer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    staging_w: u32,
    staging_h: u32,
    frame_buf: Vec<u8>,
    scale_buf: Vec<u8>,
    jpeg_buf: Vec<u8>,
    has_first_frame: bool,
}

// Safety: HybridCapturer is moved exclusively into one spawn_blocking call at a time.
unsafe impl Send for DxgiCapturer {}

impl DxgiCapturer {
    fn new() -> Option<Self> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .ok()?;

            let device = device?;
            let context = context?;
            let dxgi_device: IDXGIDevice = device.cast().ok()?;
            let adapter = dxgi_device.GetAdapter().ok()?;
            let output = adapter.EnumOutputs(0).ok()?;
            let output1: IDXGIOutput1 = output.cast().ok()?;
            let duplication = output1.DuplicateOutput(&device).ok()?;

            Some(Self {
                device,
                context,
                duplication,
                staging: None,
                staging_w: 0,
                staging_h: 0,
                frame_buf: Vec::new(),
                scale_buf: Vec::new(),
                jpeg_buf: Vec::with_capacity(128 * 1024),
                has_first_frame: false,
            })
        }
    }

    fn ensure_staging(&mut self, src_tex: &ID3D11Texture2D) -> Option<(ID3D11Texture2D, u32, u32)> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src_tex.GetDesc(&mut desc) };
        if self.staging.is_some() && self.staging_w == desc.Width && self.staging_h == desc.Height {
            return Some((self.staging.clone()?, self.staging_w, self.staging_h));
        }

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: desc.Width,
            Height: desc.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: desc.SampleDesc,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };

        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                .ok()?;
        }
        let tex = staging?;
        self.staging_w = desc.Width;
        self.staging_h = desc.Height;
        self.frame_buf
            .resize((desc.Width as usize) * (desc.Height as usize) * 4, 0);
        self.staging = Some(tex.clone());
        Some((tex, desc.Width, desc.Height))
    }

    fn downscale_bgra(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32, dst: &mut Vec<u8>) {
        dst.resize((dw as usize) * (dh as usize) * 4, 0);
        let sw_u = sw as usize;
        let dw_u = dw as usize;
        let dh_u = dh as usize;
        for y in 0..dh_u {
            let sy = ((y as u64) * (sh as u64) / (dh as u64)) as usize;
            let src_row = sy * sw_u * 4;
            let dst_row = y * dw_u * 4;
            for x in 0..dw_u {
                let sx = ((x as u64) * (sw as u64) / (dw as u64)) as usize;
                let si = src_row + sx * 4;
                let di = dst_row + x * 4;
                dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
            }
        }
    }

    fn capture(&mut self, timeout_ms: u32, quality: u8, scale_pct: u32) -> CaptureOutcome {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;

        let res = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
        };
        if let Err(err) = res {
            let code = err.code();
            if code == DXGI_ERROR_WAIT_TIMEOUT {
                return CaptureOutcome::Unchanged;
            }
            if code == DXGI_ERROR_ACCESS_LOST {
                return CaptureOutcome::NeedsReset;
            }
            return CaptureOutcome::Error;
        }

        // Guard để luôn ReleaseFrame khi thoát scope (clone COM pointer để không giữ &self)
        struct FrameGuard(IDXGIOutputDuplication);
        impl Drop for FrameGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = self.0.ReleaseFrame();
                }
            }
        }
        let _guard = FrameGuard(self.duplication.clone());

        let Some(res_obj) = resource else {
            return CaptureOutcome::Unchanged;
        };

        let Ok(src_tex): Result<ID3D11Texture2D, _> = res_obj.cast() else {
            return CaptureOutcome::Error;
        };

        let Some((staging, w, h)) = self.ensure_staging(&src_tex) else {
            return CaptureOutcome::Error;
        };

        // Bỏ qua nếu chỉ con trỏ di chuyển nhưng desktop không có vùng thay đổi (sau frame đầu tiên)
        if self.has_first_frame && frame_info.LastPresentTime == 0 {
            return CaptureOutcome::Unchanged;
        }

        unsafe {
            self.context.CopyResource(&staging, &src_tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_err()
            {
                return CaptureOutcome::Error;
            }
            let row_bytes = (w as usize) * 4;
            let pitch = mapped.RowPitch as usize;
            let src_ptr = mapped.pData.cast::<u8>();
            for y in 0..(h as usize) {
                let dst_off = y * row_bytes;
                let src_slice = std::slice::from_raw_parts(src_ptr.add(y * pitch), row_bytes);
                self.frame_buf[dst_off..dst_off + row_bytes].copy_from_slice(src_slice);
            }
            self.context.Unmap(&staging, 0);
        }

        self.has_first_frame = true;

        let scale = scale_pct.clamp(25, 150);
        let (out_w, out_h, pixels): (u32, u32, &[u8]) = if scale != 100 {
            let dw = (w * scale / 100).max(320).min(w);
            let dh = (h * scale / 100).max(180).min(h);
            if dw == w && dh == h {
                (w, h, &self.frame_buf)
            } else {
                Self::downscale_bgra(&self.frame_buf, w, h, dw, dh, &mut self.scale_buf);
                (dw, dh, &self.scale_buf)
            }
        } else {
            (w, h, &self.frame_buf)
        };

        self.jpeg_buf.clear();
        let mut enc = JpegEncoder::new(&mut self.jpeg_buf, quality.clamp(10, 95));
        enc.set_sampling_factor(SamplingFactor::R_4_2_0);
        if enc
            .encode(pixels, out_w as u16, out_h as u16, JpegColorType::Bgra)
            .is_err()
        {
            return CaptureOutcome::Error;
        }
        CaptureOutcome::Frame(self.jpeg_buf.clone())
    }
}

/// Bộ thu hình lai: ưu tiên DXGI Desktop Duplication (GPU, độ trễ thấp) và tự rơi về GDI khi cần.
pub struct HybridCapturer {
    dxgi: Option<DxgiCapturer>,
    gdi: GdiCapturer,
    last_retry: Instant,
    sent_initial: bool,
}

impl HybridCapturer {
    pub fn new() -> Self {
        Self {
            dxgi: DxgiCapturer::new(),
            gdi: GdiCapturer::new(),
            last_retry: Instant::now(),
            sent_initial: false,
        }
    }

    pub fn probe_backend() -> &'static str {
        if DxgiCapturer::new().is_some() {
            "dxgi_duplication"
        } else {
            "gdi_bitblt"
        }
    }

    pub fn capture_jpeg(&mut self, timeout_ms: u32, quality: u8, scale_pct: u32) -> Option<Vec<u8>> {
        if self.dxgi.is_none() && self.last_retry.elapsed() >= Duration::from_secs(3) {
            self.last_retry = Instant::now();
            self.dxgi = DxgiCapturer::new();
        }

        if let Some(dxgi) = self.dxgi.as_mut() {
            match dxgi.capture(timeout_ms, quality, scale_pct) {
                CaptureOutcome::Frame(bytes) => {
                    self.sent_initial = true;
                    return Some(bytes);
                }
                CaptureOutcome::Unchanged => {
                    if self.sent_initial {
                        return None;
                    }
                    // Frame đầu tiên nếu desktop đứng yên: lấy ngay bằng GDI để client hiển thị tức thì.
                    let frame = self.gdi.capture_jpeg(quality, scale_pct);
                    if frame.is_some() {
                        self.sent_initial = true;
                    }
                    return frame;
                }
                CaptureOutcome::NeedsReset | CaptureOutcome::Error => {
                    self.dxgi = None;
                    self.last_retry = Instant::now();
                }
            }
        }

        let frame = self.gdi.capture_jpeg(quality, scale_pct);
        if frame.is_some() {
            self.sent_initial = true;
        }
        frame
    }
}
