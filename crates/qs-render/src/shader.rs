//! Runtime HLSL shader compiler (`D3DCompile`, `vs_5_0` / `ps_5_0`), constant buffer helpers,
//! fullscreen quad rendering, and `44×6` `GridMesh` rendering for `page_turn`.

use crate::device::GpuContext;
use crate::{RenderError, Result};
use qs_core::color::Rgba;
use qs_core::paths::AppPaths;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_INDEX_BUFFER, D3D11_BIND_VERTEX_BUFFER,
    D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11InputLayout, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT,
};
use windows_core::{PCSTR, s};

/// Registry key for the embedded fallback fullscreen-quad vertex shader (`VSMain(SV_VertexID)`).
pub const EMBEDDED_QUAD_VS_NAME: &str = "__embedded_quad_vs";

// SPDX-License-Identifier: GPL-3.0-or-later
const EMBEDDED_QUAD_VS_SRC: &str = r#"
struct VSOutput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};

VSOutput VSMain(uint vertexId : SV_VertexID)
{
    VSOutput output;
    float2 uv = float2((float)(vertexId & 1u), (float)((vertexId >> 1u) & 1u));
    output.position = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    output.texCoord = uv;
    return output;
}
"#;

/// Vertex format for [`GridMesh`] matching `page_turn.hlsl` (`VSInput`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GridVertex {
    pub position: [f32; 4],
    pub tex_coord: [f32; 2],
}

/// Indexed triangle grid mesh for vertex-displaced effects such as `page_turn` (`44×6`).
#[derive(Clone)]
pub struct GridMesh {
    vertex_buffer: ID3D11Buffer,
    index_buffer: ID3D11Buffer,
    index_count: u32,
    cols: u32,
    rows: u32,
}

impl GridMesh {
    /// Builds a `cols × rows` quad grid spanning `u, v in [0.0, 1.0]`.
    pub fn new(device: &ID3D11Device, cols: u32, rows: u32) -> Result<Self> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let stride_x = cols + 1;

        let mut vertices = Vec::with_capacity(((cols + 1) * (rows + 1)) as usize);
        for r in 0..=rows {
            let v = r as f32 / rows as f32;
            for c in 0..=cols {
                let u = c as f32 / cols as f32;
                vertices.push(GridVertex {
                    position: [u, v, 0.0, 1.0],
                    tex_coord: [u, v],
                });
            }
        }

        let mut indices = Vec::with_capacity((cols * rows * 6) as usize);
        for r in 0..rows {
            for c in 0..cols {
                let i0 = r * stride_x + c;
                let i1 = i0 + 1;
                let i2 = i0 + stride_x;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }

        let vb_desc = D3D11_BUFFER_DESC {
            ByteWidth: (vertices.len() * std::mem::size_of::<GridVertex>()) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let vb_init = D3D11_SUBRESOURCE_DATA {
            pSysMem: vertices.as_ptr() as *const _,
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        };
        let mut vb: Option<ID3D11Buffer> = None;
        unsafe { device.CreateBuffer(&vb_desc, Some(&vb_init), Some(&mut vb))? };
        let vertex_buffer =
            vb.ok_or_else(|| RenderError::InvalidArg("CreateBuffer(VB) returned null".into()))?;

        let ib_desc = D3D11_BUFFER_DESC {
            ByteWidth: (indices.len() * std::mem::size_of::<u32>()) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_INDEX_BUFFER.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let ib_init = D3D11_SUBRESOURCE_DATA {
            pSysMem: indices.as_ptr() as *const _,
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        };
        let mut ib: Option<ID3D11Buffer> = None;
        unsafe { device.CreateBuffer(&ib_desc, Some(&ib_init), Some(&mut ib))? };
        let index_buffer =
            ib.ok_or_else(|| RenderError::InvalidArg("CreateBuffer(IB) returned null".into()))?;

        Ok(Self {
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
            cols,
            rows,
        })
    }

    /// Standard `44×6` turning-leaf mesh matching `PageTurn` (`page_turn.hlsl`).
    pub fn page_turn(device: &ID3D11Device) -> Result<Self> {
        Self::new(device, 44, 6)
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn index_count(&self) -> u32 {
        self.index_count
    }

    pub fn vertex_count(&self) -> u32 {
        (self.cols + 1) * (self.rows + 1)
    }

    /// Input element layout for [`GridVertex`].
    pub fn input_elements() -> [D3D11_INPUT_ELEMENT_DESC; 2] {
        [
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("POSITION"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 0,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
            D3D11_INPUT_ELEMENT_DESC {
                SemanticName: s!("TEXCOORD"),
                SemanticIndex: 0,
                Format: DXGI_FORMAT_R32G32_FLOAT,
                InputSlot: 0,
                AlignedByteOffset: 16,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                InstanceDataStepRate: 0,
            },
        ]
    }
}

/// Dynamic D3D11 constant buffer (`D3D11_BIND_CONSTANT_BUFFER`) rounded to 16-byte alignment.
#[derive(Clone)]
pub struct ConstantBuffer {
    buffer: ID3D11Buffer,
    byte_width: u32,
}

impl ConstantBuffer {
    pub fn new(device: &ID3D11Device, byte_width: u32) -> Result<Self> {
        let aligned = ((byte_width.max(16) + 15) / 16) * 16;
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: aligned,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut buf: Option<ID3D11Buffer> = None;
        unsafe { device.CreateBuffer(&desc, None, Some(&mut buf))? };
        let buffer =
            buf.ok_or_else(|| RenderError::InvalidArg("CreateBuffer(CB) returned null".into()))?;
        Ok(Self {
            buffer,
            byte_width: aligned,
        })
    }

    pub fn new_typed<T: Copy>(device: &ID3D11Device, ctx: &ID3D11DeviceContext, data: &T) -> Result<Self> {
        let cb = Self::new(device, std::mem::size_of::<T>() as u32)?;
        cb.update(ctx, data)?;
        Ok(cb)
    }

    pub fn update<T: Copy>(&self, ctx: &ID3D11DeviceContext, data: &T) -> Result<()> {
        let bytes = unsafe {
            std::slice::from_raw_parts((data as *const T) as *const u8, std::mem::size_of::<T>())
        };
        self.update_bytes(ctx, bytes)
    }

    pub fn update_bytes(&self, ctx: &ID3D11DeviceContext, bytes: &[u8]) -> Result<()> {
        if bytes.len() > self.byte_width as usize {
            return Err(RenderError::InvalidArg(format!(
                "constant buffer write ({} B) exceeds capacity ({} B)",
                bytes.len(),
                self.byte_width
            )));
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            ctx.Map(&self.buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.pData as *mut u8, bytes.len());
            ctx.Unmap(&self.buffer, 0);
        }
        Ok(())
    }

    pub fn raw(&self) -> &ID3D11Buffer {
        &self.buffer
    }

    pub fn byte_width(&self) -> u32 {
        self.byte_width
    }
}

struct CompiledVertexShader {
    shader: ID3D11VertexShader,
    bytecode: Vec<u8>,
}

/// Runtime HLSL shader compiler & cache (`d3dcompiler_47.dll`, SM 5.0).
pub struct ShaderRegistry {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    cache_dir: PathBuf,
    vs_cache: HashMap<String, CompiledVertexShader>,
    ps_cache: HashMap<String, ID3D11PixelShader>,
    input_layouts: HashMap<String, ID3D11InputLayout>,
    linear_sampler: ID3D11SamplerState,
    raster_no_cull: ID3D11RasterizerState,
    blend_premul: ID3D11BlendState,
    blend_opaque: ID3D11BlendState,
}

impl ShaderRegistry {
    pub fn new(gpu: &GpuContext) -> Result<Self> {
        let device = gpu.d3d_device().clone();
        let context = gpu.d3d_context().clone();

        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut linear_sampler: Option<ID3D11SamplerState> = None;
        unsafe { device.CreateSamplerState(&sampler_desc, Some(&mut linear_sampler))? };
        let linear_sampler = linear_sampler
            .ok_or_else(|| RenderError::InvalidArg("CreateSamplerState returned null".into()))?;

        let raster_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            FrontCounterClockwise: false.into(),
            DepthBias: 0,
            DepthBiasClamp: 0.0,
            SlopeScaledDepthBias: 0.0,
            DepthClipEnable: true.into(),
            ScissorEnable: false.into(),
            MultisampleEnable: false.into(),
            AntialiasedLineEnable: false.into(),
        };
        let mut raster_no_cull: Option<ID3D11RasterizerState> = None;
        unsafe { device.CreateRasterizerState(&raster_desc, Some(&mut raster_no_cull))? };
        let raster_no_cull = raster_no_cull
            .ok_or_else(|| RenderError::InvalidArg("CreateRasterizerState returned null".into()))?;

        let blend_premul = create_blend_state(&device, true)?;
        let blend_opaque = create_blend_state(&device, false)?;

        let mut reg = Self {
            device,
            context,
            cache_dir: AppPaths::resolve().cache_dir.join("shaders"),
            vs_cache: HashMap::new(),
            ps_cache: HashMap::new(),
            input_layouts: HashMap::new(),
            linear_sampler,
            raster_no_cull,
            blend_premul,
            blend_opaque,
        };
        reg.compile_vs(EMBEDDED_QUAD_VS_NAME, EMBEDDED_QUAD_VS_SRC, "VSMain")?;
        Ok(reg)
    }

    fn fnv1a_shader_key(source: &str, entry_point: &str, target: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in source
            .as_bytes()
            .iter()
            .chain(b"\0")
            .chain(entry_point.as_bytes())
            .chain(b"\0")
            .chain(target.as_bytes())
        {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    fn load_or_compile_hlsl(
        &self,
        stem: &str,
        source: &str,
        source_name: &str,
        entry_point: &str,
        target: &str,
    ) -> Result<Vec<u8>> {
        let safe_stem: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let hash = Self::fnv1a_shader_key(source, entry_point, target);
        let dxbc_path = self
            .cache_dir
            .join(format!("{safe_stem}_{target}_{hash:016x}.dxbc"));
        if let Ok(bytes) = std::fs::read(&dxbc_path) {
            if bytes.len() >= 32 {
                return Ok(bytes);
            }
        }
        let bytecode = Self::compile_hlsl(source, source_name, entry_point, target)?;
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let tmp_path = dxbc_path.with_extension("dxbc.tmp");
        if std::fs::write(&tmp_path, &bytecode).is_ok() {
            let _ = std::fs::rename(&tmp_path, &dxbc_path);
        }
        Ok(bytecode)
    }

    pub fn d3d_device(&self) -> &ID3D11Device {
        &self.device
    }

    pub fn d3d_context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    /// Compiles HLSL source into SM 5.0 DXBC bytecode (`vs_5_0`, `ps_5_0`, etc.).
    pub fn compile_hlsl(
        source: &str,
        source_name: &str,
        entry_point: &str,
        target: &str,
    ) -> Result<Vec<u8>> {
        let c_name = CString::new(source_name)
            .map_err(|e| RenderError::InvalidArg(format!("invalid source_name: {e}")))?;
        let c_entry = CString::new(entry_point)
            .map_err(|e| RenderError::InvalidArg(format!("invalid entry_point: {e}")))?;
        let c_target = CString::new(target)
            .map_err(|e| RenderError::InvalidArg(format!("invalid target: {e}")))?;

        let flags = D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3;
        let mut code_blob: Option<ID3DBlob> = None;
        let mut err_blob: Option<ID3DBlob> = None;

        let res = unsafe {
            D3DCompile(
                source.as_ptr() as *const _,
                source.len(),
                PCSTR(c_name.as_ptr() as *const u8),
                None,
                None,
                PCSTR(c_entry.as_ptr() as *const u8),
                PCSTR(c_target.as_ptr() as *const u8),
                flags,
                0,
                &mut code_blob,
                Some(&mut err_blob),
            )
        };

        if let Err(err) = res {
            let msg = err_blob
                .map(|b| blob_to_string(&b))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| err.to_string());
            return Err(RenderError::ShaderCompile {
                target: format!("{source_name}:{entry_point} ({target})"),
                message: msg,
            });
        }

        let blob = code_blob.ok_or_else(|| RenderError::ShaderCompile {
            target: format!("{source_name}:{entry_point} ({target})"),
            message: "D3DCompile returned null bytecode blob".into(),
        })?;
        Ok(blob_to_bytes(&blob))
    }

    pub fn compile_vs(&mut self, name: &str, source: &str, entry_point: &str) -> Result<()> {
        let bytecode = self.load_or_compile_hlsl(name, source, name, entry_point, "vs_5_0")?;
        let mut vs: Option<ID3D11VertexShader> = None;
        unsafe { self.device.CreateVertexShader(&bytecode, None, Some(&mut vs))? };
        let shader = vs
            .ok_or_else(|| RenderError::InvalidArg("CreateVertexShader returned null".into()))?;
        self.vs_cache.insert(
            name.to_string(),
            CompiledVertexShader { shader, bytecode },
        );
        self.input_layouts.remove(name);
        Ok(())
    }

    pub fn compile_ps(&mut self, name: &str, source: &str, entry_point: &str) -> Result<()> {
        let bytecode = self.load_or_compile_hlsl(name, source, name, entry_point, "ps_5_0")?;
        let mut ps: Option<ID3D11PixelShader> = None;
        unsafe { self.device.CreatePixelShader(&bytecode, None, Some(&mut ps))? };
        let shader = ps
            .ok_or_else(|| RenderError::InvalidArg("CreatePixelShader returned null".into()))?;
        self.ps_cache.insert(name.to_string(), shader);
        Ok(())
    }

    pub fn load_vs_file(&mut self, name: &str, path: &Path, entry_point: &str) -> Result<()> {
        let src = std::fs::read_to_string(path)?;
        let label = path.to_string_lossy();
        let bytecode = self.load_or_compile_hlsl(name, &src, &label, entry_point, "vs_5_0")?;
        let mut vs: Option<ID3D11VertexShader> = None;
        unsafe { self.device.CreateVertexShader(&bytecode, None, Some(&mut vs))? };
        let shader = vs
            .ok_or_else(|| RenderError::InvalidArg("CreateVertexShader returned null".into()))?;
        self.vs_cache.insert(
            name.to_string(),
            CompiledVertexShader { shader, bytecode },
        );
        self.input_layouts.remove(name);
        Ok(())
    }

    pub fn load_ps_file(&mut self, name: &str, path: &Path, entry_point: &str) -> Result<()> {
        let src = std::fs::read_to_string(path)?;
        let label = path.to_string_lossy();
        let bytecode = self.load_or_compile_hlsl(name, &src, &label, entry_point, "ps_5_0")?;
        let mut ps: Option<ID3D11PixelShader> = None;
        unsafe { self.device.CreatePixelShader(&bytecode, None, Some(&mut ps))? };
        let shader = ps
            .ok_or_else(|| RenderError::InvalidArg("CreatePixelShader returned null".into()))?;
        self.ps_cache.insert(name.to_string(), shader);
        Ok(())
    }

    /// Loads both `VSMain` and `PSMain` from a single `.hlsl` file (such as `page_turn.hlsl`).
    pub fn load_shader_pair(&mut self, name: &str, path: &Path) -> Result<()> {
        self.load_vs_file(name, path, "VSMain")?;
        self.load_ps_file(name, path, "PSMain")?;
        Ok(())
    }

    /// Scans a shader directory (`assets/shaders`) and compiles every `.hlsl` shader present.
    pub fn load_directory(&mut self, dir: &Path) -> Result<usize> {
        if !dir.is_dir() {
            return Ok(0);
        }
        let mut count = 0usize;
        let mut paths: Vec<_> = std::fs::read_dir(dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("hlsl"))
            })
            .collect();
        paths.sort();

        for path in paths {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let src = std::fs::read_to_string(&path)?;
            let has_vs = src.contains("VSMain");
            let has_ps = src.contains("PSMain");
            if has_vs {
                self.compile_vs(stem, &src, "VSMain")?;
            }
            if has_ps {
                self.compile_ps(stem, &src, "PSMain")?;
            }
            if has_vs || has_ps {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn has_vs(&self, name: &str) -> bool {
        self.vs_cache.contains_key(name)
    }

    pub fn has_ps(&self, name: &str) -> bool {
        self.ps_cache.contains_key(name)
    }

    pub fn vs_count(&self) -> usize {
        self.vs_cache.len()
    }

    pub fn ps_count(&self) -> usize {
        self.ps_cache.len()
    }

    /// Creates & caches an [`ID3D11InputLayout`] matching a compiled vertex shader's input signature.
    pub fn get_or_create_input_layout(
        &mut self,
        vs_name: &str,
        elements: &[D3D11_INPUT_ELEMENT_DESC],
    ) -> Result<ID3D11InputLayout> {
        if let Some(existing) = self.input_layouts.get(vs_name) {
            return Ok(existing.clone());
        }
        let vs = self
            .vs_cache
            .get(vs_name)
            .ok_or_else(|| RenderError::InvalidArg(format!("unknown vertex shader '{vs_name}'")))?;
        let mut layout: Option<ID3D11InputLayout> = None;
        unsafe {
            self.device
                .CreateInputLayout(elements, &vs.bytecode, Some(&mut layout))?;
        }
        let layout = layout
            .ok_or_else(|| RenderError::InvalidArg("CreateInputLayout returned null".into()))?;
        self.input_layouts.insert(vs_name.to_string(), layout.clone());
        Ok(layout)
    }

    /// Clears a D3D11 render target view.
    pub fn clear_rtv(&self, rtv: &ID3D11RenderTargetView, color: Rgba) {
        let rgba = [color.r * color.a, color.g * color.a, color.b * color.a, color.a];
        unsafe {
            self.context.ClearRenderTargetView(rtv, &rgba);
        }
    }

    /// Draws a 4-vertex `TRIANGLESTRIP` fullscreen quad onto `rtv` using `ps_name`.
    /// When `vs_name` is `None`, uses the embedded fallback quad vertex shader.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_fullscreen_quad(
        &self,
        rtv: &ID3D11RenderTargetView,
        viewport: (f32, f32),
        vs_name: Option<&str>,
        ps_name: &str,
        cbuffer: Option<&ConstantBuffer>,
        srvs: &[Option<&ID3D11ShaderResourceView>],
        premul_blend: bool,
    ) -> Result<()> {
        let vs_key = vs_name.unwrap_or(EMBEDDED_QUAD_VS_NAME);
        let vs = self
            .vs_cache
            .get(vs_key)
            .ok_or_else(|| RenderError::InvalidArg(format!("unknown vertex shader '{vs_key}'")))?;
        let ps = self
            .ps_cache
            .get(ps_name)
            .ok_or_else(|| RenderError::InvalidArg(format!("unknown pixel shader '{ps_name}'")))?;

        self.bind_common_pipeline(rtv, viewport, &vs.shader, ps, cbuffer, srvs, premul_blend);
        unsafe {
            self.context.IASetInputLayout(None);
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.context.Draw(4, 0);
        }
        self.unbind_pipeline(srvs.len());
        Ok(())
    }

    /// Draws an indexed [`GridMesh`] (e.g. `44×6` for `page_turn`) onto `rtv`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_grid_mesh(
        &mut self,
        rtv: &ID3D11RenderTargetView,
        viewport: (f32, f32),
        mesh: &GridMesh,
        vs_name: &str,
        ps_name: &str,
        cbuffer: Option<&ConstantBuffer>,
        srvs: &[Option<&ID3D11ShaderResourceView>],
        premul_blend: bool,
    ) -> Result<()> {
        let elements = GridMesh::input_elements();
        let layout = self.get_or_create_input_layout(vs_name, &elements)?;
        let vs = self
            .vs_cache
            .get(vs_name)
            .ok_or_else(|| RenderError::InvalidArg(format!("unknown vertex shader '{vs_name}'")))?;
        let ps = self
            .ps_cache
            .get(ps_name)
            .ok_or_else(|| RenderError::InvalidArg(format!("unknown pixel shader '{ps_name}'")))?;

        self.bind_common_pipeline(rtv, viewport, &vs.shader, ps, cbuffer, srvs, premul_blend);
        let stride = std::mem::size_of::<GridVertex>() as u32;
        let offset = 0u32;
        let vb = Some(mesh.vertex_buffer.clone());
        unsafe {
            self.context.IASetInputLayout(&layout);
            self.context
                .IASetVertexBuffers(0, 1, Some(&vb), Some(&stride), Some(&offset));
            self.context
                .IASetIndexBuffer(&mesh.index_buffer, DXGI_FORMAT_R32_UINT, 0);
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.DrawIndexed(mesh.index_count, 0, 0);
        }
        self.unbind_pipeline(srvs.len());
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_common_pipeline(
        &self,
        rtv: &ID3D11RenderTargetView,
        viewport: (f32, f32),
        vs: &ID3D11VertexShader,
        ps: &ID3D11PixelShader,
        cbuffer: Option<&ConstantBuffer>,
        srvs: &[Option<&ID3D11ShaderResourceView>],
        premul_blend: bool,
    ) {
        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: viewport.0.max(1.0),
            Height: viewport.1.max(1.0),
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let rtvs = [Some(rtv.clone())];
        let samplers = [Some(self.linear_sampler.clone())];
        let blend = if premul_blend {
            &self.blend_premul
        } else {
            &self.blend_opaque
        };
        unsafe {
            self.context.OMSetRenderTargets(Some(&rtvs), None);
            self.context.RSSetState(&self.raster_no_cull);
            self.context.RSSetViewports(Some(&[vp]));
            self.context.OMSetBlendState(blend, None, 0xFFFF_FFFF);

            self.context.VSSetShader(vs, None);
            self.context.PSSetShader(ps, None);
            self.context.PSSetSamplers(0, Some(&samplers));

            if let Some(cb) = cbuffer {
                let cbs = [Some(cb.raw().clone())];
                self.context.VSSetConstantBuffers(0, Some(&cbs));
                self.context.PSSetConstantBuffers(0, Some(&cbs));
            }
            if !srvs.is_empty() {
                let owned: Vec<Option<ID3D11ShaderResourceView>> =
                    srvs.iter().map(|s| s.cloned()).collect();
                self.context.PSSetShaderResources(0, Some(&owned));
            }
        }
    }

    fn unbind_pipeline(&self, srv_count: usize) {
        unsafe {
            if srv_count > 0 {
                let nulls: Vec<Option<ID3D11ShaderResourceView>> = vec![None; srv_count];
                self.context.PSSetShaderResources(0, Some(&nulls));
            }
            self.context.OMSetRenderTargets(None, None);
        }
    }
}

fn create_blend_state(device: &ID3D11Device, premul: bool) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: premul.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut bs: Option<ID3D11BlendState> = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut bs))? };
    bs.ok_or_else(|| RenderError::InvalidArg("CreateBlendState returned null".into()))
}

fn blob_to_bytes(blob: &ID3DBlob) -> Vec<u8> {
    unsafe {
        let ptr = blob.GetBufferPointer() as *const u8;
        let len = blob.GetBufferSize();
        if ptr.is_null() || len == 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(ptr, len).to_vec()
    }
}

fn blob_to_string(blob: &ID3DBlob) -> String {
    String::from_utf8_lossy(&blob_to_bytes(blob)).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn shader_registry_compiles_embedded_and_runtime_hlsl_and_draws() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut shaders = ShaderRegistry::new(&gpu).expect("ShaderRegistry");
        assert!(shaders.has_vs(EMBEDDED_QUAD_VS_NAME));

        let ps_src = r#"
cbuffer Uniforms : register(b0)
{
    float4 color;
};
struct PSInput
{
    float4 position : SV_POSITION;
    float2 texCoord : TEXCOORD0;
};
float4 PSMain(PSInput input) : SV_TARGET
{
    return float4(color.rgb * input.texCoord.x, color.a);
}
"#;
        shaders
            .compile_ps("solid_test", ps_src, "PSMain")
            .expect("compile_ps");
        assert!(shaders.has_ps("solid_test"));

        let target = gpu.create_offscreen_target(64, 64).expect("offscreen RTV");
        let cb = ConstantBuffer::new_typed(&gpu.d3d_device(), &gpu.d3d_context(), &[1.0f32, 0.5, 0.25, 1.0])
            .expect("ConstantBuffer");

        shaders.clear_rtv(&target.rtv, Rgba::TRANSPARENT);
        shaders
            .draw_fullscreen_quad(&target.rtv, (64.0, 64.0), None, "solid_test", Some(&cb), &[], true)
            .expect("draw_fullscreen_quad");

        // Verify diagnostic error on invalid HLSL
        let err = shaders
            .compile_ps("broken", "float4 PSMain() : SV_TARGET { return nope; }", "PSMain")
            .unwrap_err();
        match err {
            RenderError::ShaderCompile { message, .. } => {
                assert!(message.contains("nope") || message.contains("undeclared"));
            }
            other => panic!("expected ShaderCompile error, got {other:?}"),
        }

        // Verify 44x6 GridMesh geometry & compile all workspace shaders if present
        let mesh = GridMesh::page_turn(gpu.d3d_device()).expect("44x6 GridMesh");
        assert_eq!(mesh.cols(), 44);
        assert_eq!(mesh.rows(), 6);
        assert_eq!(mesh.vertex_count(), 45 * 7);
        assert_eq!(mesh.index_count(), 44 * 6 * 6);

        let shaders_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("shaders");
        if shaders_dir.is_dir() {
            let loaded = shaders
                .load_directory(&shaders_dir)
                .expect("all workspace HLSL shaders should compile with D3DCompile");
            assert!(loaded >= 20);
            assert!(shaders.has_vs("page_turn"));
            assert!(shaders.has_ps("page_turn"));

            #[repr(C)]
            #[derive(Clone, Copy)]
            struct PageTurnUniforms {
                mvp: [f32; 16],
                opacity: f32,
                page_w: f32,
                page_h: f32,
                spine_x: f32,
                dir: f32,
                spine_angle: f32,
                edge_angle: f32,
                eye: f32,
            }
            let pt_cb = ConstantBuffer::new_typed(
                gpu.d3d_device(),
                gpu.d3d_context(),
                &PageTurnUniforms {
                    mvp: [
                        2.0 / 64.0, 0.0, 0.0, 0.0,
                        0.0, -2.0 / 64.0, 0.0, 0.0,
                        0.0, 0.0, 1.0, 0.0,
                        -1.0, 1.0, 0.0, 1.0,
                    ],
                    opacity: 1.0,
                    page_w: 32.0,
                    page_h: 48.0,
                    spine_x: 32.0,
                    dir: 1.0,
                    spine_angle: 0.2,
                    edge_angle: 0.6,
                    eye: 900.0,
                },
            )
            .expect("page_turn cbuffer");
            shaders
                .draw_grid_mesh(
                    &target.rtv,
                    (64.0, 64.0),
                    &mesh,
                    "page_turn",
                    "page_turn",
                    Some(&pt_cb),
                    &[Some(&target.srv), Some(&target.srv)],
                    true,
                )
                .expect("draw_grid_mesh page_turn");
        }
    }
}
