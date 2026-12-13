//! Minimal `wgpu` 0px Instanced Quad GPU pipeline (`quad.wgsl`) with premultiplied Wayland alpha.

use std::ptr::NonNull;
use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use sigv_chroma::Rgba8;
use thiserror::Error;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};

use crate::PhysicalRect;
use crate::atlas::{ATLAS_DIM, PendingUpload, TextAndAtlasEngine};
use crate::layout::PaintCmd;

#[derive(Debug, Error)]
pub enum GpuError {
    #[error("failed to create Wayland wgpu surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("no compatible GPU adapter found")]
    NoAdapter,
    #[error("failed to request GPU device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("surface validation or lost error")]
    SurfaceLost,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    viewport_px: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    mode: u32,
    _pad: [u32; 3],
}

/// Per-frame GPU animation transform applied without resizing the Wayland swapchain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTransform {
    /// Physical-pixel translation offset applied to every rendered quad.
    pub offset_x_px: f32,
    pub offset_y_px: f32,
    /// Optional 90-degree hardware Scissor curtain clip rect in physical pixels.
    pub curtain_clip: Option<PhysicalRect>,
    /// Global alpha multiplier (`0.0..=1.0`, `1.0` for pure Slide + Clip Curtain).
    pub opacity: f32,
}

impl Default for FrameTransform {
    fn default() -> Self {
        Self {
            offset_x_px: 0.0,
            offset_y_px: 0.0,
            curtain_clip: None,
            opacity: 1.0,
        }
    }
}

fn intersect_phys(a: PhysicalRect, b: PhysicalRect) -> PhysicalRect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    PhysicalRect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0),
        h: (y1 - y0).max(0),
    }
}
fn rgba_to_srgb_f32(c: Rgba8, opacity: f32) -> [f32; 4] {
    [
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        (f32::from(c.a) / 255.0) * opacity.clamp(0.0, 1.0),
    ]
}

pub const GRAIN_TILE_DIM: u32 = 128;

/// Generate deterministic 128x128 R8 mineral film grain tile (`xorshift32`, `seed = 0x51672026`),
/// bit-exact with `design/v2-lab/assets/v2-shell.js`.
fn generate_mineral_grain_r8() -> Vec<u8> {
    let mut state: u32 = 0x5167_2026;
    let mut buf = Vec::with_capacity((GRAIN_TILE_DIM * GRAIN_TILE_DIM) as usize);
    for _ in 0..(GRAIN_TILE_DIM * GRAIN_TILE_DIM) {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        buf.push(((state >> 24) & 0xFF) as u8);
    }
    buf
}

struct BackdropState {
    key: String,
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// Shared GPU context, atlas textures, and single 0px Instanced Quad render pipeline.
pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface_format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    grain_sampler: wgpu::Sampler,
    globals_buffer: wgpu::Buffer,
    instance_buffer: Mutex<Option<(wgpu::Buffer, u64)>>,
    mask_texture: wgpu::Texture,
    color_texture: wgpu::Texture,
    grain_texture: wgpu::Texture,
    backdrop: Mutex<BackdropState>,
}

impl GpuContext {
    /// Initialize `wgpu` for Wayland surfaces, probing compatible adapter against `probe_surface`.
    pub fn new(conn: &Connection, probe_surface: &WlSurface) -> Result<(Self, GpuSurface), GpuError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(desc);

        let wgpu_surface = Self::create_wayland_surface(&instance, conn, probe_surface)?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&wgpu_surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|_| GpuError::NoAdapter)?;
        let adapter_info = adapter.get_info();
        eprintln!(
            "[sigv-render] GPU adapter: {} ({:?}, {:?}, {})",
            adapter_info.name, adapter_info.device_type, adapter_info.backend, adapter_info.driver
        );

        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("sigv-device"),
                ..Default::default()
            }))?;

        let caps = wgpu_surface.get_capabilities(&adapter);
        // Prefer non-sRGB UNORM swapchain (like Chromium/Skia/Qt on Wayland) so premultiplied
        // sRGB output strictly satisfies R <= A in both Dark and Light frosted-glass surfaces.
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };

        let present_mode = select_present_mode(&caps.present_modes);

        let ctx = Self::from_parts(instance, adapter, device, queue, surface_format);
        let gpu_surface = GpuSurface {
            surface: wgpu_surface,
            format: surface_format,
            alpha_mode,
            present_mode,
            width: 0,
            height: 0,
        };
        Ok((ctx, gpu_surface))
    }

    /// Initialize a headless offscreen `wgpu` context (`Rgba8Unorm`) for automated PNG visual
    /// verification without requiring a live Wayland compositor.
    pub fn new_headless() -> Result<Self, GpuError> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(desc);

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                ..Default::default()
            }))
        })
        .map_err(|_| GpuError::NoAdapter)?;

        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("sigv-headless-device"),
                ..Default::default()
            }))?;

        Ok(Self::from_parts(
            instance,
            adapter,
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
        ))
    }

    fn from_parts(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let mask_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-mask-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_DIM,
                height: ATLAS_DIM,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-color-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_DIM,
                height: ATLAS_DIM,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Static 128x128 R8 mineral grain tile uploaded once at init (Zero-Idle).
        let grain_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-mineral-grain-r8"),
            size: wgpu::Extent3d {
                width: GRAIN_TILE_DIM,
                height: GRAIN_TILE_DIM,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let grain_bytes = generate_mineral_grain_r8();
        queue.write_texture(
            grain_texture.as_image_copy(),
            &grain_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(GRAIN_TILE_DIM),
                rows_per_image: Some(GRAIN_TILE_DIM),
            },
            wgpu::Extent3d {
                width: GRAIN_TILE_DIM,
                height: GRAIN_TILE_DIM,
                depth_or_array_layers: 1,
            },
        );

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sigv-atlas-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let grain_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sigv-grain-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sigv-globals"),
            size: std::mem::size_of::<GlobalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sigv-quad-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        // 1x1 dummy backdrop until a full-screen lock wallpaper (`lock-wall:*`) is presented.
        let backdrop_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-backdrop-tex"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            backdrop_texture.as_image_copy(),
            &[0_u8, 0, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let bind_group = Self::create_quad_bind_group(
            &device,
            &bind_group_layout,
            &globals_buffer,
            &sampler,
            &mask_texture,
            &color_texture,
            &grain_texture,
            &grain_sampler,
            &backdrop_texture,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sigv-quad-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("quad.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sigv-quad-pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sigv-quad-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(instance_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            instance,
            adapter,
            device,
            queue,
            surface_format,
            pipeline,
            bind_group_layout,
            sampler,
            grain_sampler,
            globals_buffer,
            instance_buffer: Mutex::new(None),
            mask_texture,
            color_texture,
            grain_texture,
            backdrop: Mutex::new(BackdropState {
                key: String::new(),
                _texture: backdrop_texture,
                bind_group,
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_quad_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        globals_buffer: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        mask_texture: &wgpu::Texture,
        color_texture: &wgpu::Texture,
        grain_texture: &wgpu::Texture,
        grain_sampler: &wgpu::Sampler,
        backdrop_texture: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sigv-quad-bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &mask_texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &color_texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(
                        &grain_texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(grain_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(
                        &backdrop_texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
            ],
        })
    }

    fn ensure_backdrop_texture(&self, key: &str, width: u32, height: u32, rgba: &[u8]) -> bool {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return false;
        }
        let Ok(mut state) = self.backdrop.lock() else {
            return false;
        };
        if state.key == key {
            return true;
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-backdrop-tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            tex.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let bg = Self::create_quad_bind_group(
            &self.device,
            &self.bind_group_layout,
            &self.globals_buffer,
            &self.sampler,
            &self.mask_texture,
            &self.color_texture,
            &self.grain_texture,
            &self.grain_sampler,
            &tex,
        );
        state.key = key.to_string();
        state._texture = tex;
        state.bind_group = bg;
        true
    }

    fn current_bind_group(&self) -> wgpu::BindGroup {
        self.backdrop
            .lock()
            .expect("backdrop bind group lock")
            .bind_group
            .clone()
    }

    /// Create an additional lazy `GpuSurface` sharing this `wgpu::Device` & quad pipeline.
    pub fn create_surface(&self, conn: &Connection, wl_surface: &WlSurface) -> Result<GpuSurface, GpuError> {
        let surface = Self::create_wayland_surface(&self.instance, conn, wl_surface)?;
        let caps = surface.get_capabilities(&self.adapter);
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };
        let present_mode = select_present_mode(&caps.present_modes);
        Ok(GpuSurface {
            surface,
            format: self.surface_format,
            alpha_mode,
            present_mode,
            width: 0,
            height: 0,
        })
    }

    /// Isolated, audited unsafe bridge from Wayland handles to a `wgpu::Surface<'static>`.
    #[allow(unsafe_code)]
    fn create_wayland_surface(
        instance: &wgpu::Instance,
        conn: &Connection,
        wl_surface: &WlSurface,
    ) -> Result<wgpu::Surface<'static>, GpuError> {
        let display_ptr = NonNull::new(conn.backend().display_ptr().cast())
            .expect("Wayland wl_display pointer is non-null");
        let surface_ptr = NonNull::new(wl_surface.id().as_ptr().cast())
            .expect("Wayland wl_surface pointer is non-null");

        let raw_display_handle = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display_ptr));
        let raw_window_handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface_ptr));

        // SAFETY: `GpuSurface` is always dropped before its backing `LayerSurface` and `Connection`.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(raw_display_handle),
                raw_window_handle,
            })?
        };
        Ok(surface)
    }

    fn upload_instances(&self, flat_instances: &[QuadInstance]) -> Option<(wgpu::Buffer, u64)> {
        if flat_instances.is_empty() {
            return None;
        }
        let bytes = bytemuck::cast_slice(flat_instances);
        let needed = bytes.len() as u64;
        if let Ok(mut slot) = self.instance_buffer.lock() {
            let needs_alloc = slot.as_ref().is_none_or(|(_, cap)| *cap < needed);
            if needs_alloc {
                let cap = needed.next_power_of_two().max(4096);
                let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("sigv-quad-instances"),
                    size: cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                *slot = Some((buf, cap));
            }
            if let Some((buf, _)) = slot.as_ref() {
                self.queue.write_buffer(buf, 0, bytes);
                return Some((buf.clone(), needed));
            }
        }
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sigv-quad-instances"),
            size: needed,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buf, 0, bytes);
        Some((buf, needed))
    }

    fn flush_atlas_uploads(&self, engine: &mut TextAndAtlasEngine) {
        let (mask_cleared, mask_ups) = engine.take_mask_uploads();
        if mask_cleared {
            self.clear_texture_r8(&self.mask_texture);
        }
        for up in mask_ups {
            self.upload_rect(&self.mask_texture, 1, up);
        }

        let (color_cleared, color_ups) = engine.take_color_uploads();
        if color_cleared {
            self.clear_texture_rgba(&self.color_texture);
        }
        for up in color_ups {
            self.upload_rect(&self.color_texture, 4, up);
        }
    }

    fn clear_texture_r8(&self, tex: &wgpu::Texture) {
        let zeros = vec![0_u8; (ATLAS_DIM * ATLAS_DIM) as usize];
        self.queue.write_texture(
            tex.as_image_copy(),
            &zeros,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_DIM),
                rows_per_image: Some(ATLAS_DIM),
            },
            wgpu::Extent3d {
                width: ATLAS_DIM,
                height: ATLAS_DIM,
                depth_or_array_layers: 1,
            },
        );
    }

    fn clear_texture_rgba(&self, tex: &wgpu::Texture) {
        let zeros = vec![0_u8; (ATLAS_DIM * ATLAS_DIM * 4) as usize];
        self.queue.write_texture(
            tex.as_image_copy(),
            &zeros,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_DIM * 4),
                rows_per_image: Some(ATLAS_DIM),
            },
            wgpu::Extent3d {
                width: ATLAS_DIM,
                height: ATLAS_DIM,
                depth_or_array_layers: 1,
            },
        );
    }

    fn upload_rect(&self, tex: &wgpu::Texture, bpp: u32, up: PendingUpload) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: up.x,
                    y: up.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &up.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(up.width * bpp),
                rows_per_image: Some(up.height),
            },
            wgpu::Extent3d {
                width: up.width,
                height: up.height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Encode `PaintCmd`s into clipped `QuadInstance` ranges. If either atlas resets mid-frame,
    /// re-encodes once against the freshly cleared atlas so no quad ever references stale UVs.
    fn encode_quad_batches(
        &self,
        phys_w: u32,
        phys_h: u32,
        commands: &[PaintCmd],
        transform: FrameTransform,
        engine: &mut TextAndAtlasEngine,
    ) -> (Vec<QuadInstance>, Vec<(PhysicalRect, std::ops::Range<u32>)>) {
        let full_scissor = PhysicalRect {
            x: 0,
            y: 0,
            w: phys_w as i32,
            h: phys_h as i32,
        };
        let root_scissor = match transform.curtain_clip {
            Some(c) => intersect_phys(full_scissor, c),
            None => full_scissor,
        };
        let dx = transform.offset_x_px;
        let dy = transform.offset_y_px;
        let opacity = transform.opacity;

        let push_quad = |batches: &mut Vec<(PhysicalRect, Vec<QuadInstance>)>,
                         clip: PhysicalRect,
                         quad: QuadInstance| {
            if let Some(last) = batches.last_mut()
                && last.0 == clip
            {
                last.1.push(quad);
            } else {
                batches.push((clip, vec![quad]));
            }
        };

        let mut batches: Vec<(PhysicalRect, Vec<QuadInstance>)> = Vec::new();
        for _pass in 0..2 {
            let start_epochs = engine.atlas_epochs();
            let mut clip_stack = vec![root_scissor];
            batches.clear();
            batches.push((root_scissor, Vec::new()));

            for cmd in commands {
                match cmd {
                    PaintCmd::PushClip(c) => {
                        let shifted = PhysicalRect {
                            x: c.x + dx.round() as i32,
                            y: c.y + dy.round() as i32,
                            w: c.w,
                            h: c.h,
                        };
                        let parent = *clip_stack.last().unwrap_or(&root_scissor);
                        clip_stack.push(intersect_phys(parent, shifted));
                    }
                    PaintCmd::PopClip => {
                        if clip_stack.len() > 1 {
                            clip_stack.pop();
                        }
                    }
                    PaintCmd::SolidQuad { rect, color } => {
                        if rect.w <= 0 || rect.h <= 0 || color.a == 0 {
                            continue;
                        }
                        let clip = *clip_stack.last().unwrap_or(&root_scissor);
                        push_quad(
                            &mut batches,
                            clip,
                            QuadInstance {
                                rect: [
                                    rect.x as f32 + dx,
                                    rect.y as f32 + dy,
                                    rect.w as f32,
                                    rect.h as f32,
                                ],
                                uv: [0.0, 0.0, 1.0, 1.0],
                                color: rgba_to_srgb_f32(*color, opacity),
                                mode: 0,
                                _pad: [0; 3],
                            },
                        );
                    }
                    PaintCmd::GrainQuad { rect, color } => {
                        if rect.w <= 0 || rect.h <= 0 || color.a == 0 {
                            continue;
                        }
                        let clip = *clip_stack.last().unwrap_or(&root_scissor);
                        push_quad(
                            &mut batches,
                            clip,
                            QuadInstance {
                                rect: [
                                    rect.x as f32 + dx,
                                    rect.y as f32 + dy,
                                    rect.w as f32,
                                    rect.h as f32,
                                ],
                                uv: [0.0, 0.0, 1.0, 1.0],
                                color: rgba_to_srgb_f32(*color, opacity),
                                mode: 3,
                                _pad: [0; 3],
                            },
                        );
                    }
                    PaintCmd::TextRun {
                        origin_x_px,
                        origin_y_px,
                        buffer,
                        color,
                    } => {
                        let clip = *clip_stack.last().unwrap_or(&root_scissor);
                        let tint = rgba_to_srgb_f32(*color, opacity);
                        for run in buffer.layout_runs() {
                            let line_y = origin_y_px + run.line_y;
                            for glyph in run.glyphs {
                                let physical = glyph.physical((*origin_x_px, line_y), 1.0);
                                if let Some(cached) = engine.ensure_glyph(physical.cache_key) {
                                    let gx = (physical.x + cached.left) as f32 + dx;
                                    let gy = (physical.y - cached.top) as f32 + dy;
                                    let r = cached.region;
                                    push_quad(
                                        &mut batches,
                                        clip,
                                        QuadInstance {
                                            rect: [gx, gy, r.width as f32, r.height as f32],
                                            uv: [r.u0, r.v0, r.u1, r.v1],
                                            color: if cached.is_color {
                                                [1.0, 1.0, 1.0, tint[3]]
                                            } else {
                                                tint
                                            },
                                            mode: if cached.is_color { 2 } else { 1 },
                                            _pad: [0; 3],
                                        },
                                    );
                                }
                            }
                        }
                    }
                    PaintCmd::SvgIcon {
                        rect,
                        key,
                        svg,
                        color,
                    } => {
                        if rect.w <= 0 || rect.h <= 0 {
                            continue;
                        }
                        let size = rect.w.min(rect.h).max(8) as u32;
                        if let Some(r) = engine.ensure_svg_icon(key, svg, size) {
                            let clip = *clip_stack.last().unwrap_or(&root_scissor);
                            let side = size as i32;
                            let ox = rect.x + (rect.w - side) / 2;
                            let oy = rect.y + (rect.h - side) / 2;
                            push_quad(
                                &mut batches,
                                clip,
                                QuadInstance {
                                    rect: [
                                        ox as f32 + dx,
                                        oy as f32 + dy,
                                        side as f32,
                                        side as f32,
                                    ],
                                    uv: [r.u0, r.v0, r.u1, r.v1],
                                    color: rgba_to_srgb_f32(*color, opacity),
                                    mode: 2,
                                    _pad: [0; 3],
                                },
                            );
                        }
                    }
                    PaintCmd::RgbaImage {
                        rect,
                        key,
                        width,
                        height,
                        rgba,
                    } => {
                        if rect.w <= 0 || rect.h <= 0 {
                            continue;
                        }
                        if key.starts_with("lock-wall:") {
                            if self.ensure_backdrop_texture(key, *width, *height, rgba) {
                                let clip = *clip_stack.last().unwrap_or(&root_scissor);
                                push_quad(
                                    &mut batches,
                                    clip,
                                    QuadInstance {
                                        rect: [
                                            rect.x as f32 + dx,
                                            rect.y as f32 + dy,
                                            rect.w as f32,
                                            rect.h as f32,
                                        ],
                                        uv: [0.0, 0.0, 1.0, 1.0],
                                        color: [1.0, 1.0, 1.0, opacity.clamp(0.0, 1.0)],
                                        mode: 4,
                                        _pad: [0; 3],
                                    },
                                );
                            }
                            continue;
                        }
                        let (ox, oy, dw, dh) =
                            if *width == *height && (rect.w - rect.h).abs() <= 1 {
                                let side = rect.w.min(rect.h);
                                (
                                    rect.x + (rect.w - side) / 2,
                                    rect.y + (rect.h - side) / 2,
                                    side,
                                    side,
                                )
                            } else {
                                (rect.x, rect.y, rect.w, rect.h)
                            };
                        if let Some(r) = engine.ensure_rgba_image(
                            key,
                            *width,
                            *height,
                            rgba,
                            dw as u32,
                            dh as u32,
                        ) {
                            let clip = *clip_stack.last().unwrap_or(&root_scissor);
                            push_quad(
                                &mut batches,
                                clip,
                                QuadInstance {
                                    rect: [ox as f32 + dx, oy as f32 + dy, dw as f32, dh as f32],
                                    uv: [r.u0, r.v0, r.u1, r.v1],
                                    color: [1.0, 1.0, 1.0, opacity.clamp(0.0, 1.0)],
                                    mode: 2,
                                    _pad: [0; 3],
                                },
                            );
                        }
                    }
                }
            }

            if engine.atlas_epochs() == start_epochs {
                break;
            }
        }

        let mut flat_instances: Vec<QuadInstance> = Vec::new();
        let mut draw_ranges: Vec<(PhysicalRect, std::ops::Range<u32>)> = Vec::new();
        for (clip, mut insts) in batches {
            if insts.is_empty() {
                continue;
            }
            let start = flat_instances.len() as u32;
            flat_instances.append(&mut insts);
            let end = flat_instances.len() as u32;
            draw_ranges.push((clip, start..end));
        }
        (flat_instances, draw_ranges)
    }

    /// Encode and present a full `PaintCmd` batch onto `target` in minimal instanced draw calls.
    pub fn render_commands(
        &self,
        target: &mut GpuSurface,
        phys_w: u32,
        phys_h: u32,
        commands: &[PaintCmd],
        transform: FrameTransform,
        engine: &mut TextAndAtlasEngine,
    ) -> Result<(), GpuError> {
        if phys_w == 0 || phys_h == 0 {
            return Ok(());
        }
        target.ensure_configured(&self.device, phys_w, phys_h);

        let (flat_instances, draw_ranges) =
            self.encode_quad_batches(phys_w, phys_h, commands, transform, engine);

        // Upload any newly rasterized glyphs/icons before submitting the render pass
        self.flush_atlas_uploads(engine);

        let globals = GlobalsUniform {
            viewport_px: [phys_w as f32, phys_h as f32],
            _pad: [0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let instance_buffer = self.upload_instances(&flat_instances);
        let bind_group = self.current_bind_group();

        let frame = match target.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                target.reconfigure(&self.device, phys_w, phys_h);
                match target.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(tex)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
                    _ => return Ok(()),
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(GpuError::SurfaceLost);
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("sigv-quad-encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sigv-quad-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Clear to fully transparent premultiplied black so Wayland blur shows through
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });

            if let Some((ibuf, byte_len)) = &instance_buffer {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.set_vertex_buffer(0, ibuf.slice(0..*byte_len));

                for (clip, range) in draw_ranges {
                    let sx = clip.x.clamp(0, phys_w as i32) as u32;
                    let sy = clip.y.clamp(0, phys_h as i32) as u32;
                    let sw = (clip.w.max(0) as u32).min(phys_w.saturating_sub(sx));
                    let sh = (clip.h.max(0) as u32).min(phys_h.saturating_sub(sy));
                    if sw == 0 || sh == 0 {
                        continue;
                    }
                    pass.set_scissor_rect(sx, sy, sw, sh);
                    pass.draw(0..4, range);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
        Ok(())
    }

    /// Render a `PaintCmd` stream into an offscreen `Rgba8Unorm` texture and read back straight
    /// RGBA8 pixels for automated pixel-accurate visual verification against `design/v2-lab/`.
    pub fn render_commands_offscreen(
        &self,
        phys_w: u32,
        phys_h: u32,
        commands: &[PaintCmd],
        transform: FrameTransform,
        engine: &mut TextAndAtlasEngine,
        clear_bg: Rgba8,
    ) -> Result<Vec<u8>, GpuError> {
        if phys_w == 0 || phys_h == 0 {
            return Ok(Vec::new());
        }

        let (flat_instances, draw_ranges) =
            self.encode_quad_batches(phys_w, phys_h, commands, transform, engine);

        self.flush_atlas_uploads(engine);

        let globals = GlobalsUniform {
            viewport_px: [phys_w as f32, phys_h as f32],
            _pad: [0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let instance_buffer = self.upload_instances(&flat_instances);
        let bind_group = self.current_bind_group();

        let out_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sigv-offscreen-target"),
            size: wgpu::Extent3d {
                width: phys_w,
                height: phys_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let unpadded_bpr = phys_w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sigv-offscreen-readback"),
            size: u64::from(padded_bpr) * u64::from(phys_h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let ca = f64::from(clear_bg.a) / 255.0;
        let clear = wgpu::Color {
            r: (f64::from(clear_bg.r) / 255.0) * ca,
            g: (f64::from(clear_bg.g) / 255.0) * ca,
            b: (f64::from(clear_bg.b) / 255.0) * ca,
            a: ca,
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("sigv-offscreen-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sigv-offscreen-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            if let Some((ibuf, byte_len)) = &instance_buffer {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.set_vertex_buffer(0, ibuf.slice(0..*byte_len));
                for (clip, range) in draw_ranges {
                    let sx = clip.x.clamp(0, phys_w as i32) as u32;
                    let sy = clip.y.clamp(0, phys_h as i32) as u32;
                    let sw = (clip.w.max(0) as u32).min(phys_w.saturating_sub(sx));
                    let sh = (clip.h.max(0) as u32).min(phys_h.saturating_sub(sy));
                    if sw == 0 || sh == 0 {
                        continue;
                    }
                    pass.set_scissor_rect(sx, sy, sw, sh);
                    pass.draw(0..4, range);
                }
            }
        }
        encoder.copy_texture_to_buffer(
            out_tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(phys_h),
                },
            },
            wgpu::Extent3d {
                width: phys_w,
                height: phys_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| GpuError::SurfaceLost)?
            .map_err(|_| GpuError::SurfaceLost)?;

        let mapped = slice.get_mapped_range().map_err(|_| GpuError::SurfaceLost)?;
        let mut rgba = Vec::with_capacity((phys_w * phys_h * 4) as usize);
        for y in 0..phys_h {
            let row_start = (y * padded_bpr) as usize;
            let row = &mapped[row_start..row_start + (unpadded_bpr as usize)];
            for px in row.as_chunks::<4>().0 {
                let a = px[3];
                if a > 0 && a < 255 {
                    let af = f32::from(a) / 255.0;
                    rgba.push(((f32::from(px[0]) / af).min(255.0)) as u8);
                    rgba.push(((f32::from(px[1]) / af).min(255.0)) as u8);
                    rgba.push(((f32::from(px[2]) / af).min(255.0)) as u8);
                    rgba.push(a);
                } else {
                    rgba.extend_from_slice(px);
                }
            }
        }
        drop(mapped);
        readback.unmap();
        Ok(rgba)
    }
}

/// Prefer non-blocking Wayland presentation (`Mailbox` > `Immediate` > `FifoRelaxed` > `Fifo`)
/// because SIGV already paces all animations strictly with `wl_surface.frame()` callbacks, and
/// `PresentMode::Fifo` on occluded or multi-surface layer-shell swapchains stalls `get_current_texture`.
fn select_present_mode(modes: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    for preferred in [
        wgpu::PresentMode::Mailbox,
        wgpu::PresentMode::Immediate,
        wgpu::PresentMode::FifoRelaxed,
        wgpu::PresentMode::Fifo,
    ] {
        if modes.contains(&preferred) {
            return preferred;
        }
    }
    wgpu::PresentMode::Fifo
}

/// Per-layer-surface `wgpu` swapchain wrapper (lazily created and destroyed on unmap).
pub struct GpuSurface {
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    present_mode: wgpu::PresentMode,
    width: u32,
    height: u32,
}

impl GpuSurface {
    fn ensure_configured(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self.width == width && self.height == height {
            return;
        }
        self.reconfigure(device, width, height);
    }

    fn reconfigure(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: self.format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: self.present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: self.alpha_mode,
            view_formats: vec![],
        };
        self.surface.configure(device, &config);
    }
}
