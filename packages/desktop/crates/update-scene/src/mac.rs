use super::Scene;
use std::ffi::c_void;
use wgpu::{CurrentSurfaceTexture, TextureFormat};

pub struct Overlay {
    scene: Scene,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    presented: bool,
}

impl Overlay {
    unsafe fn new(layer: *mut c_void, width: f32, height: f32, scale: f32) -> Option<Self> {
        let instance = wgpu::Instance::default();
        // SAFETY: Swift owns the CAMetalLayer for the lifetime of this helper.
        let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer)) }.ok()?;
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: Some(&surface), ..Default::default() })).ok()?;
        // The default limits cap textures at 8192 px, smaller than a wide window on a Retina display.
        let limits = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&limits)).ok()?;
        let mut config = surface.get_default_config(&adapter, (width * scale).round() as u32, (height * scale).round() as u32)?;
        config.format = TextureFormat::Bgra8Unorm;
        config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        surface.configure(&device, &config);
        let scene = Scene::new(&device, &queue, config.format, [width, height]).ok()?;
        Some(Self { scene, surface, device, queue, presented: false })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn scene_create(layer: *mut c_void, width: f32, height: f32, scale: f32) -> *mut Overlay {
    unsafe { Overlay::new(layer, width, height, scale) }.map_or(std::ptr::null_mut(), |scene| Box::into_raw(Box::new(scene)))
}

#[unsafe(no_mangle)]
extern "C" fn scene_draw(overlay: &mut Overlay, time: f32, ready: f32, sweep: f32) -> bool {
    let frame = match overlay.surface.get_current_texture() {
        CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => frame,
        CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded if overlay.presented => return true,
        _ => return false,
    };
    overlay.scene.draw(&overlay.device, &overlay.queue, &frame.texture.create_view(&Default::default()), time, ready, sweep);
    overlay.queue.present(frame);
    overlay.presented = true;
    true
}
