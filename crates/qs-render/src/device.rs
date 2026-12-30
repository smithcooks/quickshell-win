//! Core GPU & Windows imaging initialization:
//! - Direct3D 11 (`ID3D11Device`, Feature Level `11_0` with `10_1`/`10_0` & WARP fallback)
//! - DXGI (`IDXGIDevice1`, `IDXGIFactory2`)
//! - Direct2D 1.3 (`ID2D1Factory1`, `ID2D1Device`, shared `ID2D1DeviceContext`)
//! - DirectComposition (`IDCompositionDevice`)
//! - DirectWrite (`IDWriteFactory`)
//! - Windows Imaging Component (`IWICImagingFactory`, `CoInitializeEx` safe)

use crate::{RenderError, Result};
use std::path::Path;
use windows::Win32::Foundation::{GENERIC_READ, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_OPTIONS,
    D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_DEBUG,
    D3D11_CREATE_DEVICE_FLAG, D3D11_MAP_READ, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11RenderTargetView,
    ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice1, IDXGIDevice3, IDXGIFactory2, IDXGISurface};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapClipper, IWICBitmapDecoder,
    IWICBitmapScaler, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
    WICRect,
};
use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_core::{HSTRING, Interface};

/// RAII COM initialization guard safe for STA/MTA-already-initialized threads.
struct ComGuard {
    owns_com: bool,
}

impl ComGuard {
    fn acquire() -> Result<Self> {
        let flags = COINIT(COINIT_APARTMENTTHREADED.0 | COINIT_DISABLE_OLE1DDE.0);
        let hr = unsafe { CoInitializeEx(None, flags) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { owns_com: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized COM in another apartment mode (e.g. MTA); safe to use COM,
            // and we must NOT call CoUninitialize on Drop.
            Ok(Self { owns_com: false })
        } else {
            Err(windows_core::Error::from_hresult(hr).into())
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owns_com {
            unsafe { CoUninitialize() };
        }
    }
}

/// CPU-side decoded image in premultiplied 32bpp BGRA (`DXGI_FORMAT_B8G8R8A8_UNORM`).
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixels: Vec<u8>,
}

/// Offscreen GPU surface usable simultaneously as a D3D11 RTV/SRV and a Direct2D target bitmap.
#[derive(Clone)]
pub struct OffscreenTarget {
    pub texture: ID3D11Texture2D,
    pub rtv: ID3D11RenderTargetView,
    pub srv: ID3D11ShaderResourceView,
    pub d2d_bitmap: ID2D1Bitmap1,
    pub width: u32,
    pub height: u32,
}

/// Shared hardware-accelerated graphics context for all shell windows.
pub struct GpuContext {
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    dxgi_device: IDXGIDevice1,
    dxgi_factory: IDXGIFactory2,
    d2d_factory: ID2D1Factory1,
    d2d_device: ID2D1Device,
    d2d_context: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    dwrite_factory: IDWriteFactory,
    wic: IWICImagingFactory,
    feature_level: D3D_FEATURE_LEVEL,
    adapter_name: String,
    is_warp: bool,
    // Kept last so CoUninitialize runs after every COM object is released.
    _com: ComGuard,
}

impl GpuContext {
    /// Initializes D3D11 (Feature Level 11_0 with 10_1/10_0 & WARP fallback), DXGI, Direct2D,
    /// DirectComposition, DirectWrite, and WIC.
    pub fn new() -> Result<Self> {
        let com = ComGuard::acquire()?;

        let (d3d_device, d3d_context, feature_level, is_warp) = create_d3d11_device()?;

        if let Ok(mt) = d3d_device.cast::<ID3D11Multithread>() {
            let _ = unsafe { mt.SetMultithreadProtected(true) };
        }

        let dxgi_device: IDXGIDevice1 = d3d_device.cast()?;
        unsafe {
            let _ = dxgi_device.SetMaximumFrameLatency(1);
        }

        let adapter: IDXGIAdapter = unsafe { dxgi_device.GetAdapter()? };
        let adapter_name = unsafe {
            adapter
                .GetDesc()
                .map(|d| {
                    let end = d
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(d.Description.len());
                    String::from_utf16_lossy(&d.Description[..end])
                })
                .unwrap_or_else(|_| "Unknown Adapter".to_string())
        };
        let dxgi_factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };

        let factory_opts = D2D1_FACTORY_OPTIONS::default();
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, Some(&factory_opts))? };
        let d2d_device: ID2D1Device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        let d2d_context: ID2D1DeviceContext =
            unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };

        let dcomp: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

        Ok(Self {
            d3d_device,
            d3d_context,
            dxgi_device,
            dxgi_factory,
            d2d_factory,
            d2d_device,
            d2d_context,
            dcomp,
            dwrite_factory,
            wic,
            feature_level,
            adapter_name,
            is_warp,
            _com: com,
        })
    }

    pub fn d3d_device(&self) -> &ID3D11Device {
        &self.d3d_device
    }

    pub fn d3d_context(&self) -> &ID3D11DeviceContext {
        &self.d3d_context
    }

    pub fn dxgi_device(&self) -> &IDXGIDevice1 {
        &self.dxgi_device
    }

    pub fn dxgi_factory(&self) -> &IDXGIFactory2 {
        &self.dxgi_factory
    }

    pub fn d2d_factory(&self) -> &ID2D1Factory1 {
        &self.d2d_factory
    }

    pub fn d2d_device(&self) -> &ID2D1Device {
        &self.d2d_device
    }

    pub fn d2d_context(&self) -> &ID2D1DeviceContext {
        &self.d2d_context
    }

    pub fn dcomp(&self) -> &IDCompositionDevice {
        &self.dcomp
    }

    pub fn dwrite_factory(&self) -> &IDWriteFactory {
        &self.dwrite_factory
    }

    pub fn wic(&self) -> &IWICImagingFactory {
        &self.wic
    }

    pub fn feature_level(&self) -> D3D_FEATURE_LEVEL {
        self.feature_level
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn is_warp(&self) -> bool {
        self.is_warp
    }

    /// Flushes queued D3D11 work, trims DXGI/driver UMD buffers, and compacts free process heap pages.
    pub fn trim(&self) {
        unsafe {
            self.d3d_context.ClearState();
            self.d3d_context.Flush();
            if let Ok(d3) = self.dxgi_device.cast::<IDXGIDevice3>() {
                d3.Trim();
            }
            if let Ok(heap) = GetProcessHeap() {
                let _ = HeapCompact(heap, HEAP_FLAGS(0));
            }
        }
    }

    /// Creates a new `ID2D1DeviceContext` bound to the shared `ID2D1Device` (for a `LayerWindow`).
    pub fn create_d2d_context(&self) -> Result<ID2D1DeviceContext> {
        let ctx = unsafe { self.d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        Ok(ctx)
    }

    /// Decodes PNG/JPEG/GIF/BMP/ICO file from disk via WIC into premultiplied 32bpp BGRA pixels.
    pub fn decode_wic_file_pbgra(&self, path: &Path) -> Result<DecodedImage> {
        let wide = HSTRING::from(path.as_os_str());
        let decoder: IWICBitmapDecoder = unsafe {
            self.wic.CreateDecoderFromFilename(
                &wide,
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?
        };
        self.decode_from_decoder(&decoder, None)
    }

    /// Decodes an image file via WIC, center-cropping and downscaling via Fant interpolation when
    /// larger than `(target_w, target_h)` so high-resolution wallpapers do not bloat CPU/UMA RAM.
    pub fn decode_wic_file_pbgra_cover(
        &self,
        path: &Path,
        target_w: u32,
        target_h: u32,
    ) -> Result<DecodedImage> {
        let wide = HSTRING::from(path.as_os_str());
        let decoder: IWICBitmapDecoder = unsafe {
            self.wic.CreateDecoderFromFilename(
                &wide,
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?
        };
        self.decode_from_decoder(&decoder, Some((target_w, target_h)))
    }

    /// Decodes PNG/JPEG/GIF/BMP/ICO bytes in memory via WIC into premultiplied 32bpp BGRA pixels.
    pub fn decode_wic_bytes_pbgra(&self, bytes: &[u8]) -> Result<DecodedImage> {
        if bytes.is_empty() {
            return Err(RenderError::InvalidArg("empty image buffer".into()));
        }
        let stream = unsafe { self.wic.CreateStream()? };
        // `bytes` remains alive and immutable across stream + decoder + CopyPixels.
        unsafe {
            stream.InitializeFromMemory(bytes)?;
        }
        let decoder: IWICBitmapDecoder = unsafe {
            self.wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
        };
        self.decode_from_decoder(&decoder, None)
    }

    fn decode_from_decoder(
        &self,
        decoder: &IWICBitmapDecoder,
        cover_target: Option<(u32, u32)>,
    ) -> Result<DecodedImage> {
        let frame = unsafe { decoder.GetFrame(0)? };
        let mut source: IWICBitmapSource = frame.cast()?;

        if let Some((tw, th)) = cover_target {
            if tw > 0 && th > 0 {
                let mut ow = 0u32;
                let mut oh = 0u32;
                unsafe { source.GetSize(&mut ow, &mut oh)? };
                if ow > tw && oh > th {
                    let target_aspect = tw as f64 / th as f64;
                    let src_aspect = ow as f64 / oh as f64;
                    let (cw, ch, cx, cy) = if src_aspect > target_aspect {
                        let cw = ((oh as f64) * target_aspect).round().clamp(1.0, ow as f64) as u32;
                        (cw, oh, (ow - cw) / 2, 0)
                    } else {
                        let ch = ((ow as f64) / target_aspect).round().clamp(1.0, oh as f64) as u32;
                        (ow, ch, 0, (oh - ch) / 2)
                    };
                    let clipper: IWICBitmapClipper = unsafe { self.wic.CreateBitmapClipper()? };
                    let rect = WICRect {
                        X: cx as i32,
                        Y: cy as i32,
                        Width: cw as i32,
                        Height: ch as i32,
                    };
                    unsafe { clipper.Initialize(&source, &rect)? };
                    let scaler: IWICBitmapScaler = unsafe { self.wic.CreateBitmapScaler()? };
                    unsafe { scaler.Initialize(&clipper, tw, th, WICBitmapInterpolationModeFant)? };
                    source = scaler.cast()?;
                }
            }
        }

        let converter = unsafe { self.wic.CreateFormatConverter()? };
        unsafe {
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
        }
        let mut width = 0u32;
        let mut height = 0u32;
        unsafe { converter.GetSize(&mut width, &mut height)? };
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidArg("image has zero dimensions".into()));
        }
        let stride = width
            .checked_mul(4)
            .ok_or_else(|| RenderError::InvalidArg("image stride overflow".into()))?;
        let byte_len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| RenderError::InvalidArg("image buffer overflow".into()))?;
        let mut pixels = vec![0u8; byte_len];
        unsafe {
            converter.CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        }
        Ok(DecodedImage {
            width,
            height,
            stride,
            pixels,
        })
    }

    /// Uploads a decoded premultiplied-BGRA image into an `ID2D1Bitmap1` usable across all contexts
    /// sharing this `GpuContext`.
    pub fn bitmap_from_decoded(&self, decoded: &DecodedImage) -> Result<ID2D1Bitmap1> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: Default::default(),
        };
        let size = D2D_SIZE_U {
            width: decoded.width,
            height: decoded.height,
        };
        let bmp = unsafe {
            self.d2d_context.CreateBitmap(
                size,
                Some(decoded.pixels.as_ptr() as *const _),
                decoded.stride,
                &props,
            )?
        };
        Ok(bmp)
    }

    /// Loads an image file via WIC into an `ID2D1Bitmap1`.
    pub fn load_bitmap_from_file(&self, path: &Path) -> Result<ID2D1Bitmap1> {
        let decoded = self.decode_wic_file_pbgra(path)?;
        self.bitmap_from_decoded(&decoded)
    }

    /// Loads image bytes via WIC into an `ID2D1Bitmap1`.
    pub fn load_bitmap_from_bytes(&self, bytes: &[u8]) -> Result<ID2D1Bitmap1> {
        let decoded = self.decode_wic_bytes_pbgra(bytes)?;
        self.bitmap_from_decoded(&decoded)
    }

    /// Uploads a decoded premultiplied-BGRA image into an immutable `ID3D11Texture2D` + SRV.
    pub fn srv_from_decoded(
        &self,
        decoded: &DecodedImage,
    ) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: decoded.width,
            Height: decoded.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: decoded.pixels.as_ptr() as *const _,
            SysMemPitch: decoded.stride,
            SysMemSlicePitch: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d_device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))?;
        }
        let tex = tex.ok_or_else(|| RenderError::InvalidArg("CreateTexture2D returned null".into()))?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            self.d3d_device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        }
        let srv = srv.ok_or_else(|| RenderError::InvalidArg("CreateShaderResourceView returned null".into()))?;
        Ok((tex, srv))
    }

    /// Loads an image file via WIC into an `ID3D11ShaderResourceView` (+ texture & dimensions).
    pub fn load_srv_from_file(
        &self,
        path: &Path,
    ) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView, u32, u32)> {
        let decoded = self.decode_wic_file_pbgra(path)?;
        let (tex, srv) = self.srv_from_decoded(&decoded)?;
        Ok((tex, srv, decoded.width, decoded.height))
    }

    /// Loads image bytes via WIC into an `ID3D11ShaderResourceView` (+ texture & dimensions).
    pub fn load_srv_from_bytes(
        &self,
        bytes: &[u8],
    ) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView, u32, u32)> {
        let decoded = self.decode_wic_bytes_pbgra(bytes)?;
        let (tex, srv) = self.srv_from_decoded(&decoded)?;
        Ok((tex, srv, decoded.width, decoded.height))
    }

    /// Creates a dynamic `N × 1` `R8_UNORM` texture + SRV (for `cava.hlsl` bar data upload).
    pub fn create_1d_data_srv(
        &self,
        values: &[u8],
    ) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
        if values.is_empty() {
            return Err(RenderError::InvalidArg("1D data texture requires >= 1 texel".into()));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: values.len() as u32,
            Height: 1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: values.as_ptr() as *const _,
            SysMemPitch: values.len() as u32,
            SysMemSlicePitch: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d_device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))?;
        }
        let tex = tex.ok_or_else(|| RenderError::InvalidArg("CreateTexture2D returned null".into()))?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            self.d3d_device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        }
        let srv = srv.ok_or_else(|| RenderError::InvalidArg("CreateShaderResourceView returned null".into()))?;
        Ok((tex, srv))
    }

    /// Updates a dynamic `N × 1` `R8_UNORM` texture created by [`Self::create_1d_data_srv`].
    pub fn update_1d_data_texture(&self, tex: &ID3D11Texture2D, values: &[u8]) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        let copy_len = values.len().min(desc.Width as usize);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.d3d_context
                .Map(tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(values.as_ptr(), mapped.pData as *mut u8, copy_len);
            self.d3d_context.Unmap(tex, 0);
        }
        Ok(())
    }

    /// Allocates an offscreen `BGRA8` render target shared between D3D11 (RTV + SRV) and Direct2D.
    pub fn create_offscreen_target(&self, width: u32, height: u32) -> Result<OffscreenTarget> {
        let w = width.max(1);
        let h = height.max(1);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d_device
                .CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        let texture = tex.ok_or_else(|| RenderError::InvalidArg("CreateTexture2D returned null".into()))?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            self.d3d_device
                .CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
        }
        let rtv = rtv.ok_or_else(|| RenderError::InvalidArg("CreateRenderTargetView returned null".into()))?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            self.d3d_device
                .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
        }
        let srv = srv.ok_or_else(|| RenderError::InvalidArg("CreateShaderResourceView returned null".into()))?;

        let surface: IDXGISurface = texture.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: Default::default(),
        };
        let d2d_bitmap = unsafe {
            self.d2d_context
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?
        };
        Ok(OffscreenTarget {
            texture,
            rtv,
            srv,
            d2d_bitmap,
            width: w,
            height: h,
        })
    }

    /// Begins a Direct2D drawing batch targeting an [`OffscreenTarget`] (pair with `end_offscreen_d2d`).
    pub fn begin_offscreen_d2d(&self, target: &OffscreenTarget) -> Result<crate::canvas::DrawCtx> {
        unsafe {
            self.d2d_context.SetTarget(&target.d2d_bitmap);
            self.d2d_context.SetDpi(96.0, 96.0);
            self.d2d_context.BeginDraw();
        }
        crate::canvas::DrawCtx::new(self.d2d_context.clone(), self.d2d_factory.clone())
    }

    /// Ends an offscreen Direct2D batch and detaches the target bitmap.
    pub fn end_offscreen_d2d(&self) -> Result<()> {
        let res = unsafe { self.d2d_context.EndDraw(None, None) };
        unsafe { self.d2d_context.SetTarget(None) };
        match res {
            Ok(()) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Reads back straight-alpha `RGBA8` pixels from an [`OffscreenTarget`] onto CPU memory.
    pub fn readback_offscreen_rgba(&self, target: &OffscreenTarget) -> Result<Vec<u8>> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { target.texture.GetDesc(&mut desc) };
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;

        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d_device
                .CreateTexture2D(&desc, None, Some(&mut staging))?;
        }
        let staging =
            staging.ok_or_else(|| RenderError::InvalidArg("CreateTexture2D staging nil".into()))?;
        unsafe {
            self.d3d_context.Flush();
            self.d3d_context.CopyResource(&staging, &target.texture);
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.d3d_context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        }
        let w = target.width as usize;
        let h = target.height as usize;
        let mut rgba = vec![0u8; w * h * 4];
        unsafe {
            let src = mapped.pData as *const u8;
            let pitch = mapped.RowPitch as usize;
            for y in 0..h {
                let row_src = std::slice::from_raw_parts(src.add(y * pitch), w * 4);
                let row_dst = &mut rgba[y * w * 4..(y + 1) * w * 4];
                for x in 0..w {
                    let si = x * 4;
                    let b = row_src[si];
                    let g = row_src[si + 1];
                    let r = row_src[si + 2];
                    let a = row_src[si + 3];
                    if a > 0 && a < 255 {
                        let af = a as f32 / 255.0;
                        row_dst[si] = ((r as f32 / af).min(255.0)) as u8;
                        row_dst[si + 1] = ((g as f32 / af).min(255.0)) as u8;
                        row_dst[si + 2] = ((b as f32 / af).min(255.0)) as u8;
                    } else {
                        row_dst[si] = r;
                        row_dst[si + 1] = g;
                        row_dst[si + 2] = b;
                    }
                    row_dst[si + 3] = a;
                }
            }
            self.d3d_context.Unmap(&staging, 0);
        }
        Ok(rgba)
    }
}

fn create_d3d11_device() -> Result<(ID3D11Device, ID3D11DeviceContext, D3D_FEATURE_LEVEL, bool)> {
    let levels = [
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let want_debug = std::env::var_os("QS_D3D_DEBUG").is_some_and(|v| v == "1");
    let base_flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;

    for (driver, is_warp) in [(D3D_DRIVER_TYPE_HARDWARE, false), (D3D_DRIVER_TYPE_WARP, true)] {
        let flag_attempts: &[D3D11_CREATE_DEVICE_FLAG] = if want_debug {
            &[
                D3D11_CREATE_DEVICE_FLAG(base_flags.0 | D3D11_CREATE_DEVICE_DEBUG.0),
                base_flags,
            ]
        } else {
            &[base_flags]
        };

        for &flags in flag_attempts {
            let mut dev: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            let mut fl = D3D_FEATURE_LEVEL::default();
            let res = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    Default::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev),
                    Some(&mut fl),
                    Some(&mut ctx),
                )
            };
            if res.is_ok() {
                if let (Some(d), Some(c)) = (dev, ctx) {
                    return Ok((d, c, fl, is_warp));
                }
            }
        }
    }

    // Re-run once to surface the exact HRESULT from hardware device creation.
    let mut dev: Option<ID3D11Device> = None;
    let mut ctx: Option<ID3D11DeviceContext> = None;
    let mut fl = D3D_FEATURE_LEVEL::default();
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            base_flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            Some(&mut fl),
            Some(&mut ctx),
        )?;
    }
    Err(RenderError::InvalidArg("D3D11CreateDevice returned null".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_bmp_2x2() -> Vec<u8> {
        // Uncompressed 32bpp BI_RGB BMP (bottom-up 2x2)
        let mut bmp = Vec::with_capacity(54 + 16);
        let file_size: u32 = 54 + 16;
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&file_size.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&54u32.to_le_bytes());
        // BITMAPINFOHEADER
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&2i32.to_le_bytes());
        bmp.extend_from_slice(&2i32.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&16u32.to_le_bytes());
        bmp.extend_from_slice(&2835i32.to_le_bytes());
        bmp.extend_from_slice(&2835i32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        // 4 pixels (BGRA)
        for _ in 0..4 {
            bmp.extend_from_slice(&[0x10, 0x80, 0xFF, 0xFF]);
        }
        bmp
    }

    #[test]
    fn gpu_context_initializes_and_loads_wic_resources() {
        let gpu = GpuContext::new().expect("GpuContext::new should initialize on Windows 10");
        assert!(
            gpu.feature_level() == D3D_FEATURE_LEVEL_11_0
                || gpu.feature_level() == D3D_FEATURE_LEVEL_10_1
                || gpu.feature_level() == D3D_FEATURE_LEVEL_10_0
        );
        assert!(!gpu.adapter_name().is_empty());

        let bmp_bytes = minimal_bmp_2x2();
        let decoded = gpu
            .decode_wic_bytes_pbgra(&bmp_bytes)
            .expect("WIC should decode 2x2 BMP");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.pixels.len(), 16);

        let _d2d_bmp = gpu.bitmap_from_decoded(&decoded).expect("ID2D1Bitmap1 upload");
        let (_tex, _srv) = gpu.srv_from_decoded(&decoded).expect("ID3D11ShaderResourceView upload");

        let (data_tex, _data_srv) = gpu
            .create_1d_data_srv(&[10, 50, 128, 255])
            .expect("1D data SRV");
        gpu.update_1d_data_texture(&data_tex, &[20, 80, 160, 200])
            .expect("update 1D data texture");

        let offscreen = gpu
            .create_offscreen_target(64, 64)
            .expect("offscreen shared target");
        assert_eq!(offscreen.width, 64);
        assert_eq!(offscreen.height, 64);
    }

    #[test]
    fn com_guard_handles_already_initialized_mta_thread() {
        let handle = std::thread::spawn(|| {
            use windows::Win32::System::Com::COINIT_MULTITHREADED;
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let gpu = GpuContext::new().expect("GpuContext::new on MTA thread");
            assert!(!gpu.adapter_name().is_empty());
            unsafe { CoUninitialize() };
        });
        handle.join().expect("thread join");
    }
}
