use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::settings::GlassParams;
use eframe::egui::{self, Color32, Rect, Shape};
use eframe::egui_wgpu::{self, wgpu};

const GLASS_WGSL: &str = r#"
struct Uniforms {
    rect: vec4<f32>,
    screen: vec4<f32>,
    optics: vec4<f32>,
    tint: vec4<f32>,
    style: vec4<f32>,
    misc: vec4<f32>,
    base_bg: vec4<f32>,
    l0_draw: vec4<f32>,
    l0_uv: vec4<f32>,
    l0_vis: vec4<f32>,
    l1_draw: vec4<f32>,
    l1_uv: vec4<f32>,
    l1_vis: vec4<f32>,
    divider: vec4<f32>,
    spec: vec4<f32>,
    shadow_p: vec4<f32>,
    light: vec4<f32>,
    chip0_rect: vec4<f32>,
    chip0_col: vec4<f32>,
    chip1_rect: vec4<f32>,
    chip1_col: vec4<f32>,
    fx: vec4<f32>,
    color_adj: vec4<f32>,
};

@group(0) @binding(0) var tex0: texture_2d<f32>;
@group(0) @binding(1) var tex1: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;
@group(1) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) pos_pt: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let ndc = positions[vi];
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.pos_pt = vec2<f32>(
        (ndc.x * 0.5 + 0.5) * u.screen.x,
        (0.5 - ndc.y * 0.5) * u.screen.y
    );
    return out;
}

fn linear_from_gamma_rgb(srgb: vec3<f32>) -> vec3<f32> {
    let cutoff = srgb < vec3<f32>(0.04045);
    let lower = srgb / 12.92;
    let higher = pow((srgb + 0.055) / 1.055, vec3<f32>(2.4));
    return select(higher, lower, cutoff);
}

fn sd_round_box(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let hs = max(half_size, vec2<f32>(0.5));
    let rr = clamp(r, 0.0, min(hs.x, hs.y));
    let b = max(hs - vec2<f32>(rr), vec2<f32>(0.0));
    let q = abs(p) - b;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

fn sdf_grad(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> vec2<f32> {
    let e = 1.25;
    let dx = sd_round_box(p + vec2<f32>(e, 0.0), half_size, r) - sd_round_box(p - vec2<f32>(e, 0.0), half_size, r);
    let dy = sd_round_box(p + vec2<f32>(0.0, e), half_size, r) - sd_round_box(p - vec2<f32>(0.0, e), half_size, r);
    return normalize(vec2<f32>(dx, dy) + vec2<f32>(0.00001, 0.0));
}

fn sample_scene(q: vec2<f32>) -> vec3<f32> {
    var col = u.base_bg.rgb;
    if u.misc.y > 0.5 {
        if u.l0_vis.z > u.l0_vis.x && u.l0_vis.w > u.l0_vis.y {
            if q.x >= u.l0_vis.x && q.x <= u.l0_vis.z && q.y >= u.l0_vis.y && q.y <= u.l0_vis.w {
                let f = (q - u.l0_draw.xy) / max(u.l0_draw.zw, vec2<f32>(1.0));
                let uv = u.l0_uv.xy + f * u.l0_uv.zw;
                col = textureSampleLevel(tex0, tex_sampler, uv, 0.0).rgb;
            }
        }
        if u.l1_vis.z > u.l1_vis.x && u.l1_vis.w > u.l1_vis.y {
            if q.x >= u.l1_vis.x && q.x <= u.l1_vis.z && q.y >= u.l1_vis.y && q.y <= u.l1_vis.w {
                let f = (q - u.l1_draw.xy) / max(u.l1_draw.zw, vec2<f32>(1.0));
                let uv = u.l1_uv.xy + f * u.l1_uv.zw;
                col = textureSampleLevel(tex1, tex_sampler, uv, 0.0).rgb;
            }
        }
    }
    if u.chip0_rect.z > u.chip0_rect.x + 0.01 && u.chip0_rect.w > u.chip0_rect.y + 0.01 {
        let hs0 = (u.chip0_rect.zw - u.chip0_rect.xy) * 0.5;
        let d0 = sd_round_box(q - (u.chip0_rect.xy + u.chip0_rect.zw) * 0.5, hs0, min(u.chip0_col.w, min(hs0.x, hs0.y)));
        let a0 = 1.0 - smoothstep(-0.65, 0.65, d0);
        col = mix(col, u.chip0_col.rgb, a0);
    }
    if u.chip1_rect.z > u.chip1_rect.x + 0.01 && u.chip1_rect.w > u.chip1_rect.y + 0.01 {
        let hs1 = (u.chip1_rect.zw - u.chip1_rect.xy) * 0.5;
        let d1 = sd_round_box(q - (u.chip1_rect.xy + u.chip1_rect.zw) * 0.5, hs1, min(u.chip1_col.w, min(hs1.x, hs1.y)));
        let a1 = 1.0 - smoothstep(-0.65, 0.65, d1);
        col = mix(col, u.chip1_col.rgb, a1);
    }
    return col;
}

fn sat_boost(c: vec3<f32>, sat: f32) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(luma), c, sat), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn vibrance_boost(c: vec3<f32>, vib: f32) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    var s = 0.0;
    if mx > 0.0001 {
        s = (mx - mn) / mx;
    }
    let factor = 1.0 + (vib - 1.0) * (1.0 - s);
    return clamp(mix(vec3<f32>(luma), c, factor), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if u.fx.x > 1.5 {
        let amt = clamp(u.fx.y, 0.0, 1.0);
        if amt <= 0.002 {
            return vec4<f32>(0.0);
        }
        let uv = clamp(in.pos_pt / max(u.screen.xy, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0));
        let c_soft = textureSampleLevel(tex0, tex_sampler, uv, 0.0).rgb;
        let c_heavy = textureSampleLevel(tex1, tex_sampler, uv, 0.0).rgb;
        let m = smoothstep(0.05, 0.95, amt);
        var col = mix(c_soft, c_heavy, m);
        let luma = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
        col = mix(col, vec3<f32>(luma), 0.82 * amt);
        col = col * (1.0 - 0.44 * amt);
        if u.misc.z > 0.5 {
            col = linear_from_gamma_rgb(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
        }
        return vec4<f32>(col * amt, amt);
    }

    let center = (u.rect.xy + u.rect.zw) * 0.5;
    let half_size = max((u.rect.zw - u.rect.xy) * 0.5, vec2<f32>(0.5));
    let radius = clamp(u.screen.z, 0.0, min(half_size.x, half_size.y));
    let p = in.pos_pt - center;

    let d = sd_round_box(p, half_size, radius);
    let aa = max(fwidth(d), 1.0);
    let grad = sdf_grad(p, half_size, radius);

    let coverage = 1.0 - smoothstep(-0.5 * aa, 0.5 * aa, d);

    let shadow_strength = u.style.w;
    var shadow_alpha = 0.0;
    if shadow_strength > 0.001 {
        let s_blur = max(u.shadow_p.x, 0.5);
        let s_off = u.shadow_p.y;
        let s_spread = max(u.shadow_p.z, 8.0);
        let d_sh = sd_round_box(p - vec2<f32>(0.0, s_off), half_size, radius);
        let outside = max(d_sh, 0.0);
        let t = clamp(outside / s_spread, 0.0, 1.0);
        let fade = (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t);
        shadow_alpha = shadow_strength * fade * exp(-outside / max(s_blur * 2.6, 2.0));
    }

    let opacity = clamp(u.style.z, 0.0, 1.0);

    var glass_rgb = u.base_bg.rgb;
    if coverage > 0.001 {
        let bevel = max(u.screen.w, 1.0);
        let u_depth = clamp(-d / bevel, 0.0, 1.0);
        let lens_w = smoothstep(0.0, 1.0, 1.0 - u_depth);

        let refr_pt = u.optics.x;
        let disp = u.optics.y;
        let center_ca = u.optics.w;

        let half_diag = max(length(half_size), 1.0);
        let radial = p / half_diag;
        let refr_vec = -grad * (refr_pt * lens_w);

        let q_r = in.pos_pt + refr_vec * (1.0 - disp) + radial * center_ca;
        let q_g = in.pos_pt + refr_vec;
        let q_b = in.pos_pt + refr_vec * (1.0 + disp) - radial * center_ca;

        let blur_r = max(u.optics.z, 0.0);
        let rot = ign(floor(in.pos_pt)) * 6.2831853;
        let cr_rot = cos(rot);
        let sr_rot = sin(rot);
        let n_samp = clamp(u32(u.shadow_p.w + 0.5), 1u, 64u);
        let nf = f32(n_samp);
        var acc = vec3<f32>(0.0);
        for (var i = 0u; i < n_samp; i = i + 1u) {
            let fi = f32(i) + 0.5;
            let rr = sqrt(fi / nf) * blur_r;
            let a = f32(i) * 2.39996323;
            let off0 = vec2<f32>(cos(a), sin(a)) * rr;
            let off = vec2<f32>(off0.x * cr_rot - off0.y * sr_rot, off0.x * sr_rot + off0.y * cr_rot);
            acc.x = acc.x + sample_scene(q_r + off).r;
            acc.y = acc.y + sample_scene(q_g + off).g;
            acc.z = acc.z + sample_scene(q_b + off).b;
        }
        var bg = acc / nf;
        bg = sat_boost(bg, u.style.y);
        bg = vibrance_boost(bg, u.color_adj.x);
        bg = clamp((bg - vec3<f32>(0.42)) * u.color_adj.y + vec3<f32>(0.42), vec3<f32>(0.0), vec3<f32>(1.0));
        bg = clamp(bg * u.base_bg.w, vec3<f32>(0.0), vec3<f32>(1.0));

        let tint = u.tint;
        glass_rgb = mix(bg, tint.rgb, tint.a);

        glass_rgb = glass_rgb * u.color_adj.z;
        glass_rgb = mix(glass_rgb, vec3<f32>(0.11, 0.115, 0.135), u.color_adj.w);
        glass_rgb = clamp(glass_rgb, vec3<f32>(0.0), vec3<f32>(1.0));

        let light_dir = vec2<f32>(u.light.x, u.light.y);
        let ndl = dot(grad, light_dir);
        let up_lit = clamp(ndl, 0.0, 1.0);
        let down_lit = clamp(-ndl, 0.0, 1.0);

        let t_edge = max(-d, 0.0);
        let spec_env = pow(up_lit, 2.0) * 0.8 + 0.2 * pow(down_lit, 2.0);
        let sx = (t_edge - u.spec.x) / max(u.spec.y, aa * 0.9);
        let spec_val = exp(-sx * sx) * spec_env * u.style.x;
        glass_rgb = glass_rgb * (1.0 - spec_val * 0.25) + vec3<f32>(spec_val);

        let shade_x = (t_edge - 1.6) / max(3.8, aa);
        let inner_shade = exp(-shade_x * shade_x) * pow(down_lit, 1.4) * u.spec.z;
        glass_rgb = glass_rgb * (1.0 - inner_shade);

        let rim_base = u.misc.x;
        let rim_bright = rim_base * (0.45 + 0.55 * clamp(0.5 + 0.5 * ndl, 0.0, 1.0));
        let rw = max(u.spec.w, 0.75);
        let rim_alpha = (1.0 - smoothstep(rw * 0.3, rw * 0.3 + aa, abs(d + rw * 0.85))) * rim_bright;
        glass_rgb = mix(glass_rgb, vec3<f32>(1.0), rim_alpha);

        let rel_y = clamp((in.pos_pt.y - u.rect.y) / max(u.rect.w - u.rect.y, 1.0), 0.0, 1.0);
        let sheen = (1.0 - rel_y) * (1.0 - rel_y) * u.misc.w;
        glass_rgb = clamp(glass_rgb + vec3<f32>(sheen), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    var out_rgb = glass_rgb;
    if u.misc.z > 0.5 {
        out_rgb = linear_from_gamma_rgb(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    }

    let a_glass = coverage * opacity;
    let a_shadow = shadow_alpha * (1.0 - coverage) * opacity;
    let out_a = a_glass + a_shadow * (1.0 - a_glass);
    if out_a <= 0.0004 {
        return vec4<f32>(0.0);
    }
    let premul_rgb = out_rgb * a_glass;
    return vec4<f32>(premul_rgb, out_a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct GlassUniforms {
    rect: [f32; 4],
    screen: [f32; 4],
    optics: [f32; 4],
    tint: [f32; 4],
    style: [f32; 4],
    misc: [f32; 4],
    base_bg: [f32; 4],
    l0_draw: [f32; 4],
    l0_uv: [f32; 4],
    l0_vis: [f32; 4],
    l1_draw: [f32; 4],
    l1_uv: [f32; 4],
    l1_vis: [f32; 4],
    divider: [f32; 4],
    spec: [f32; 4],
    shadow_p: [f32; 4],
    light: [f32; 4],
    chip0_rect: [f32; 4],
    chip0_col: [f32; 4],
    chip1_rect: [f32; 4],
    chip1_col: [f32; 4],
    fx: [f32; 4],
    color_adj: [f32; 4],
}

impl GlassUniforms {
    fn as_bytes(&self) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                (self as *const GlassUniforms).cast::<u8>(),
                std::mem::size_of::<GlassUniforms>(),
            )
        }
    }
}

pub struct GlassShared {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    tex_bgl: wgpu::BindGroupLayout,
    param_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    fallback_view: wgpu::TextureView,
    output_is_srgb: bool,
    cache: Mutex<HashMap<(u64, u64), wgpu::BindGroup>>,
}

static SHARED: OnceLock<Arc<GlassShared>> = OnceLock::new();
static LIVE_PARAMS: OnceLock<RwLock<GlassParams>> = OnceLock::new();
static PERF_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_perf_mode(on: bool) {
    let forced = if cfg!(feature = "pro") { true } else { on };
    PERF_MODE.store(forced, Ordering::Relaxed);
}

pub fn perf_mode() -> bool {
    if cfg!(feature = "pro") {
        true
    } else {
        PERF_MODE.load(Ordering::Relaxed)
    }
}

pub fn sync_params(p: &GlassParams) {
    let mut q = *p;
    q.sanitize();
    if let Some(lock) = LIVE_PARAMS.get() {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = q;
    } else {
        let _ = LIVE_PARAMS.set(RwLock::new(q));
    }
}

fn current_params() -> GlassParams {
    match LIVE_PARAMS.get() {
        Some(lock) => *lock.read().unwrap_or_else(|e| e.into_inner()),
        None => GlassParams::default(),
    }
}

pub fn params() -> GlassParams {
    current_params()
}

pub fn radius() -> f32 {
    current_params().radius
}

pub fn is_enabled() -> bool {
    !cfg!(feature = "pro") && is_available() && current_params().enabled && !perf_mode()
}

pub fn init(render_state: &eframe::egui_wgpu::RenderState) {
    if cfg!(feature = "pro") || SHARED.get().is_some() {
        return;
    }
    let device = &render_state.device;
    let queue = &render_state.queue;
    let target_format = render_state.target_format;
    let output_is_srgb = target_format.is_srgb();

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("secondlook_liquid_glass"),
        source: wgpu::ShaderSource::Wgsl(GLASS_WGSL.into()),
    });

    let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sl_glass_tex_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });

    let param_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sl_glass_param_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sl_glass_pl"),
        bind_group_layouts: &[Some(&tex_bgl), Some(&param_bgl)],
        immediate_size: 0,
    });

    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sl_glass_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            entry_point: Some("vs_main"),
            module: &module,
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            unclipped_depth: false,
            conservative: false,
            cull_mode: None,
            front_face: wgpu::FrontFace::default(),
            polygon_mode: wgpu::PolygonMode::default(),
            strip_index_format: None,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            alpha_to_coverage_enabled: false,
            count: 1,
            mask: !0,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                        operation: wgpu::BlendOperation::Add,
                    },
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sl_glass_sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        lod_min_clamp: 0.0,
        lod_max_clamp: 0.0,
        compare: None,
        anisotropy_clamp: 1,
        border_color: None,
    });

    let fallback_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sl_glass_fallback_tex"),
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
        wgpu::TexelCopyTextureInfo {
            texture: &fallback_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &[24, 25, 30, 255],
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
    let fallback_view = fallback_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let shared = Arc::new(GlassShared {
        device: device.clone(),
        queue: queue.clone(),
        pipeline,
        tex_bgl,
        param_bgl,
        sampler,
        fallback_view,
        output_is_srgb,
        cache: Mutex::new(HashMap::new()),
    });
    let _ = SHARED.set(shared);
}

pub fn is_available() -> bool {
    !cfg!(feature = "pro") && SHARED.get().is_some()
}

fn shared() -> Option<&'static Arc<GlassShared>> {
    SHARED.get()
}

static NEXT_TEX_KEY: AtomicU64 = AtomicU64::new(1);

pub struct GlassTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    key: u64,
    avg_luma: f32,
    grid_luma: [f32; 256],
}

impl GlassTexture {
    pub fn from_rgba(image: &image::RgbaImage) -> Option<Arc<Self>> {
        let shared = shared()?;
        let w = image.width().max(1);
        let h = image.height().max(1);
        let mut luma_sum = 0.0f32;
        let mut luma_cnt = 0u32;
        for (idx, px) in image.pixels().enumerate() {
            if idx % 4 == 0 {
                luma_sum += (0.2126 * px.0[0] as f32 + 0.7152 * px.0[1] as f32 + 0.0722 * px.0[2] as f32)
                    / 255.0;
                luma_cnt += 1;
            }
        }
        let avg_luma = if luma_cnt > 0 {
            luma_sum / luma_cnt as f32
        } else {
            0.0
        };
        let mut cell_sum = [0.0f32; 256];
        let mut cell_cnt = [0u32; 256];
        for y in 0..h {
            let gy = ((y as usize * 16) / h as usize).min(15);
            for x in 0..w {
                let px = image.get_pixel(x, y);
                if px.0[3] < 16 {
                    continue;
                }
                let gx = ((x as usize * 16) / w as usize).min(15);
                let idx = gy * 16 + gx;
                cell_sum[idx] += (0.2126 * px.0[0] as f32
                    + 0.7152 * px.0[1] as f32
                    + 0.0722 * px.0[2] as f32)
                    / 255.0;
                cell_cnt[idx] += 1;
            }
        }
        let mut grid_luma = [avg_luma; 256];
        for i in 0..256 {
            if cell_cnt[i] > 0 {
                grid_luma[i] = cell_sum[i] / cell_cnt[i] as f32;
            }
        }
        let texture = shared.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sl_glass_backdrop_tex"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        shared.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            image.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Some(Arc::new(Self {
            _texture: texture,
            view,
            key: NEXT_TEX_KEY.fetch_add(1, Ordering::Relaxed),
            avg_luma,
            grid_luma,
        }))
    }

    fn luma_in_uv(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> f32 {
        let (ua, ub) = (u0.clamp(0.0, 1.0), u1.clamp(0.0, 1.0));
        let (va, vb) = (v0.clamp(0.0, 1.0), v1.clamp(0.0, 1.0));
        let (umin, umax) = if ua <= ub { (ua, ub) } else { (ub, ua) };
        let (vmin, vmax) = if va <= vb { (va, vb) } else { (vb, va) };
        let mut sum = 0.0f32;
        let mut wsum = 0.0f32;
        for gy in 0..16usize {
            let cy0 = gy as f32 / 16.0;
            let cy1 = (gy + 1) as f32 / 16.0;
            let ih = (cy1.min(vmax) - cy0.max(vmin)).max(0.0);
            if ih <= 0.0 {
                continue;
            }
            for gx in 0..16usize {
                let cx0 = gx as f32 / 16.0;
                let cx1 = (gx + 1) as f32 / 16.0;
                let iw = (cx1.min(umax) - cx0.max(umin)).max(0.0);
                if iw <= 0.0 {
                    continue;
                }
                let area = iw * ih;
                sum += self.grid_luma[gy * 16 + gx] * area;
                wsum += area;
            }
        }
        if wsum > 0.0 { sum / wsum } else { self.avg_luma }
    }
}

#[derive(Clone)]
pub struct GlassLayer {
    pub tex: Arc<GlassTexture>,
    pub draw_rect: Rect,
    pub uv: Rect,
    pub visible: Rect,
}

#[derive(Clone, Copy)]
pub struct GlassChip {
    pub rect: Rect,
    pub radius: f32,
    pub color: Color32,
}

#[derive(Clone)]
pub struct GlassScene {
    pub base_bg: Color32,
    pub layer0: Option<GlassLayer>,
    pub layer1: Option<GlassLayer>,
    pub chips: [Option<GlassChip>; 2],
}

impl Default for GlassScene {
    fn default() -> Self {
        Self {
            base_bg: Color32::from_rgb(20, 21, 25),
            layer0: None,
            layer1: None,
            chips: [None, None],
        }
    }
}

pub fn chip_scene(base_bg: Color32, chips: [Option<GlassChip>; 2]) -> GlassScene {
    GlassScene {
        base_bg,
        chips,
        ..GlassScene::default()
    }
}

fn chip_arrays(chip: Option<GlassChip>) -> ([f32; 4], [f32; 4]) {
    match chip {
        Some(c) if c.rect.width() > 0.1 && c.rect.height() > 0.1 => (
            rect_minmax(c.rect),
            [c.color.r() as f32 / 255.0, c.color.g() as f32 / 255.0, c.color.b() as f32 / 255.0, c.radius],
        ),
        _ => ([0.0; 4], [0.0, 0.0, 0.0, 0.0]),
    }
}

struct GlassCallback {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    tex_bg: wgpu::BindGroup,
    params_bg: wgpu::BindGroup,
    uniforms: GlassUniforms,
    outer_rect: Rect,
    clip_limit: Rect,
}

impl egui_wgpu::CallbackTrait for GlassCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        _callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let mut u = self.uniforms;
        u.screen[0] = screen_descriptor.size_in_pixels[0] as f32 / screen_descriptor.pixels_per_point;
        u.screen[1] = screen_descriptor.size_in_pixels[1] as f32 / screen_descriptor.pixels_per_point;
        queue.write_buffer(&self.uniform_buf, 0, u.as_bytes());
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _callback_resources: &egui_wgpu::CallbackResources,
    ) {
        let clip = self.clip_limit.intersect(self.outer_rect);
        let ppp = info.pixels_per_point;
        let x0 = (clip.min.x * ppp).floor().max(0.0);
        let y0 = (clip.min.y * ppp).floor().max(0.0);
        let x1 = (clip.max.x * ppp).ceil().min(info.screen_size_px[0] as f32);
        let y1 = (clip.max.y * ppp).ceil().min(info.screen_size_px[1] as f32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        render_pass.set_viewport(
            0.0,
            0.0,
            info.screen_size_px[0] as f32,
            info.screen_size_px[1] as f32,
            0.0,
            1.0,
        );
        render_pass.set_scissor_rect(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &self.tex_bg, &[]);
        render_pass.set_bind_group(1, &self.params_bg, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

pub fn paint(
    painter: &egui::Painter,
    rect: Rect,
    scene: Option<&GlassScene>,
    id: egui::Id,
    opacity: f32,
) {
    if !is_enabled() {
        return;
    }
    painter.add(make_shape(rect, scene, id, opacity));
}

#[derive(Clone, Copy, Default)]
pub struct ShapeOverrides {
    pub radius: Option<f32>,
    pub tint: Option<[u8; 3]>,
    pub tint_alpha: Option<f32>,
    pub rim_alpha: Option<f32>,
    pub highlight: Option<f32>,
    pub shadow: Option<f32>,
    pub brightness: Option<f32>,
    pub adaptive: Option<bool>,
}

pub fn make_shape(
    rect: Rect,
    scene: Option<&GlassScene>,
    id: egui::Id,
    opacity: f32,
) -> Shape {
    make_shape_over(rect, scene, id, opacity, ShapeOverrides::default())
}

pub fn make_shape_over(
    rect: Rect,
    scene: Option<&GlassScene>,
    id: egui::Id,
    opacity: f32,
    over: ShapeOverrides,
) -> Shape {
    make_shape_over_clipped(rect, scene, id, opacity, over, None)
}

pub fn make_shape_over_clipped(
    rect: Rect,
    scene: Option<&GlassScene>,
    id: egui::Id,
    opacity: f32,
    over: ShapeOverrides,
    clip_limit: Option<Rect>,
) -> Shape {
    make_shape_impl(rect, scene, id, opacity, over, [0.0; 4], true, clip_limit)
}

pub fn paint_screen_backdrop(
    painter: &egui::Painter,
    rect: Rect,
    soft_tex: &Arc<GlassTexture>,
    heavy_tex: &Arc<GlassTexture>,
    id: egui::Id,
    amount: f32,
) {
    let amt = amount.clamp(0.0, 1.0);
    if amt <= 0.002 || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    if is_available() {
        let full_uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let layer = |tex: &Arc<GlassTexture>| {
            Some(GlassLayer {
                tex: tex.clone(),
                draw_rect: rect,
                uv: full_uv,
                visible: rect,
            })
        };
        let scene = GlassScene {
            base_bg: Color32::from_rgb(18, 19, 23),
            layer0: layer(soft_tex),
            layer1: layer(heavy_tex),
            chips: [None, None],
        };
        let over = ShapeOverrides {
            shadow: Some(0.0),
            ..ShapeOverrides::default()
        };
        let sh = make_shape_impl(
            rect,
            Some(&scene),
            id,
            1.0,
            over,
            [2.0, amt, 24.0, 0.0],
            false,
            Some(rect),
        );
        painter.add(sh);
    } else {
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_rgba_unmultiplied(8, 9, 12, (180.0 * amt) as u8),
        );
    }
}

fn overlap_area(a: Rect, b: Rect) -> f32 {
    let r = a.intersect(b);
    if r.width() > 0.0 && r.height() > 0.0 {
        r.width() * r.height()
    } else {
        0.0
    }
}

fn color_luma_srgb(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn uniform_adaptive_glass(
    rect: Rect,
    scene: Option<&GlassScene>,
    p: &GlassParams,
    over: &ShapeOverrides,
    base_bg: Color32,
    tint_rgb: [u8; 3],
    tint_alpha: f32,
) -> (f32, f32) {
    if over.adaptive == Some(false) {
        return (1.0, 0.0);
    }
    let ad_strength = if over.adaptive.unwrap_or(p.adaptive_brightness) {
        p.adaptive_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if ad_strength <= 0.001 {
        return (1.0, 0.0);
    }

    let total_area = (rect.width() * rect.height()).max(1.0);
    let mut luma_weighted = 0.0f32;
    let mut layer_w_sum = 0.0f32;
    for layer in scene
        .and_then(|s| s.layer0.as_ref())
        .into_iter()
        .chain(scene.and_then(|s| s.layer1.as_ref()))
    {
        if layer.visible.width() > 0.1 && layer.visible.height() > 0.1 {
            let w = overlap_area(rect, layer.visible);
            if w > 0.0 {
                let ov = rect.intersect(layer.visible);
                let iw = layer.draw_rect.width().max(1e-4);
                let ih = layer.draw_rect.height().max(1e-4);
                let u0 = layer.uv.min.x + ((ov.left() - layer.draw_rect.left()) / iw) * layer.uv.width();
                let u1 = layer.uv.min.x + ((ov.right() - layer.draw_rect.left()) / iw) * layer.uv.width();
                let v0 = layer.uv.min.y + ((ov.top() - layer.draw_rect.top()) / ih) * layer.uv.height();
                let v1 = layer.uv.min.y + ((ov.bottom() - layer.draw_rect.top()) / ih) * layer.uv.height();
                let local_lum = layer.tex.luma_in_uv(u0, v0, u1, v1);
                luma_weighted += local_lum * w;
                layer_w_sum += w;
            }
        }
    }
    let bg_w = (total_area - layer_w_sum).max(0.0);
    let bg_lum = color_luma_srgb([
        base_bg.r() as f32 / 255.0,
        base_bg.g() as f32 / 255.0,
        base_bg.b() as f32 / 255.0,
    ]);
    luma_weighted += bg_lum * bg_w;
    let mut lum = luma_weighted / total_area;
    lum = ((lum - 0.42) * p.contrast + 0.42).clamp(0.0, 1.0);
    let brightness = over.brightness.unwrap_or(p.brightness);
    lum = (lum * brightness).clamp(0.0, 1.0);
    let tint_lum = color_luma_srgb([
        tint_rgb[0] as f32 / 255.0,
        tint_rgb[1] as f32 / 255.0,
        tint_rgb[2] as f32 / 255.0,
    ]);
    lum = (lum * (1.0 - tint_alpha.clamp(0.0, 1.0)) + tint_lum * tint_alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);

    let target_luma = p.adaptive_target_luma.clamp(0.15, 0.8);
    let over_l = (lum - target_luma).max(0.0);
    if over_l <= 0.0005 {
        return (1.0, 0.0);
    }
    let excess_t = (over_l / (1.0 - target_luma).max(0.001)).clamp(0.0, 1.0);
    let to_target = (target_luma / lum.max(0.0001)).clamp(0.0, 1.0);
    let mult = 1.0 - ad_strength * (1.0 - to_target);
    let veil = (ad_strength * (0.25 + 0.35 * excess_t)).clamp(0.0, 0.65);
    (mult.clamp(0.05, 1.0), veil)
}

fn make_shape_impl(
    rect: Rect,
    scene: Option<&GlassScene>,
    _id: egui::Id,
    opacity: f32,
    over: ShapeOverrides,
    fx: [f32; 4],
    require_enabled: bool,
    clip_limit: Option<Rect>,
) -> Shape {
    if (require_enabled && !is_enabled()) || rect.width() < 2.0 || rect.height() < 2.0 {
        return Shape::Noop;
    }
    let Some(shared) = shared() else {
        return Shape::Noop;
    };
    let p = current_params();

    let view0 = scene
        .and_then(|s| s.layer0.as_ref())
        .map(|l| &l.tex.view)
        .unwrap_or(&shared.fallback_view);
    let view1 = scene
        .and_then(|s| s.layer1.as_ref())
        .map(|l| &l.tex.view)
        .unwrap_or(&shared.fallback_view);
    let keys = (
        scene
            .and_then(|s| s.layer0.as_ref())
            .map(|l| l.tex.key)
            .unwrap_or(0),
        scene
            .and_then(|s| s.layer1.as_ref())
            .map(|l| l.tex.key)
            .unwrap_or(0),
    );

    let tex_bg = {
        let mut cache = shared.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bg) = cache.get(&keys) {
            bg.clone()
        } else {
            if cache.len() >= 32 {
                cache.clear();
            }
            let bg = shared.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sl_glass_tex_bg"),
                layout: &shared.tex_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view0),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&shared.sampler),
                    },
                ],
            });
            cache.insert(keys, bg.clone());
            bg
        }
    };

    let base_bg = scene.map(|s| s.base_bg).unwrap_or(Color32::from_rgb(20, 21, 25));
    let (l0_draw, l0_uv, l0_vis) = layer_arrays(scene.and_then(|s| s.layer0.as_ref()));
    let (l1_draw, l1_uv, l1_vis) = layer_arrays(scene.and_then(|s| s.layer1.as_ref()));

    let ang = p.light_angle.to_radians();
    let lx = ang.cos();
    let ly = ang.sin();

    let shadow_spread = (p.shadow_blur * 3.0 + p.shadow_offset + 12.0).clamp(15.0, 110.0);

    let radius = over.radius.unwrap_or(p.radius);
    let tint_rgb = over.tint.unwrap_or(p.tint);
    let tint_alpha = over.tint_alpha.unwrap_or(p.tint_alpha);
    let rim_alpha = over.rim_alpha.unwrap_or(p.rim_alpha);
    let highlight = over.highlight.unwrap_or(p.highlight);
    let shadow = over.shadow.unwrap_or(p.shadow);
    let (adaptive_mult, adaptive_veil) =
        uniform_adaptive_glass(rect, scene, &p, &over, base_bg, tint_rgb, tint_alpha);

    let uniforms = GlassUniforms {
        rect: rect_minmax(rect),
        screen: [0.0, 0.0, radius, p.bevel],
        optics: [p.refraction, p.dispersion, p.blur_radius, p.center_ca],
        tint: [
            tint_rgb[0] as f32 / 255.0,
            tint_rgb[1] as f32 / 255.0,
            tint_rgb[2] as f32 / 255.0,
            tint_alpha.clamp(0.0, 1.0),
        ],
        style: [
            highlight,
            p.saturation,
            opacity.clamp(0.0, 1.0),
            shadow,
        ],
        misc: [
            rim_alpha,
            if scene.map(|s| s.layer0.is_some() || s.layer1.is_some()).unwrap_or(false) {
                1.0
            } else {
                0.0
            },
            if shared.output_is_srgb { 1.0 } else { 0.0 },
            p.sheen,
        ],
        base_bg: [
            base_bg.r() as f32 / 255.0,
            base_bg.g() as f32 / 255.0,
            base_bg.b() as f32 / 255.0,
            over.brightness.unwrap_or(p.brightness),
        ],
        l0_draw,
        l0_uv,
        l0_vis,
        l1_draw,
        l1_uv,
        l1_vis,
        divider: [0.0; 4],
        spec: [p.highlight_offset, p.highlight_width, p.inner_shade, p.rim_width],
        shadow_p: [p.shadow_blur, p.shadow_offset, shadow_spread, p.blur_samples as f32],
        light: [lx, ly, 0.0, 0.0],
        chip0_rect: chip_arrays(scene.and_then(|s| s.chips[0])).0,
        chip0_col: chip_arrays(scene.and_then(|s| s.chips[0])).1,
        chip1_rect: chip_arrays(scene.and_then(|s| s.chips[1])).0,
        chip1_col: chip_arrays(scene.and_then(|s| s.chips[1])).1,
        fx,
        color_adj: [p.vibrance, p.contrast, adaptive_mult, adaptive_veil],
    };

    let shadow_pad = if shadow > 0.01 {
        shadow_spread + 4.0
    } else {
        2.0
    };
    let outer_rect = rect.expand(shadow_pad);
    let limit = clip_limit.unwrap_or(outer_rect);
    let cb_rect = outer_rect.intersect(limit);
    if cb_rect.width() < 1.0 || cb_rect.height() < 1.0 {
        return Shape::Noop;
    }

    let uniform_buf = shared.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sl_glass_uniform"),
        size: std::mem::size_of::<GlassUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let params_bg = shared.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sl_glass_params_bg"),
        layout: &shared.param_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buf.as_entire_binding(),
        }],
    });

    let cb = GlassCallback {
        pipeline: shared.pipeline.clone(),
        uniform_buf,
        tex_bg,
        params_bg,
        uniforms,
        outer_rect,
        clip_limit: limit,
    };
    let paint_cb = egui_wgpu::Callback::new_paint_callback(cb_rect, cb);
    Shape::Callback(paint_cb)
}

fn layer_arrays(layer: Option<&GlassLayer>) -> ([f32; 4], [f32; 4], [f32; 4]) {
    match layer {
        Some(l) if l.visible.width() > 0.0 && l.visible.height() > 0.0 => (
            rect_xywh(l.draw_rect),
            [
                l.uv.min.x,
                l.uv.min.y,
                l.uv.width(),
                l.uv.height(),
            ],
            rect_minmax(l.visible),
        ),
        _ => ([0.0; 4], [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0]),
    }
}

fn rect_xywh(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.width(), r.height()]
}

fn rect_minmax(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y]
}
