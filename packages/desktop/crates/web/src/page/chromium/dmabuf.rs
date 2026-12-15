//! Copies a frame Chromium shares as a DMA-BUF into a texture on the app's Vulkan device, before CEF reuses it.
//!
//! Ported from cef-rs's `osr_texture_import` (MIT/Apache-2.0), whose `accelerated_osr` pins an older wgpu.

use ash::vk;
use cef::AcceleratedPaintInfo;
use cef::sys::cef_color_type_t;
use std::ffi::CStr;
use std::os::fd::{AsRawFd, BorrowedFd, IntoRawFd, RawFd};
use wgpu::hal::api::Vulkan;

/// The Vulkan backend maps this combination of read usages to GENERAL.
const EXTERNAL_TEXTURE_STATE: wgpu::TextureUses = wgpu::TextureUses::COPY_SRC.union(wgpu::TextureUses::RESOURCE);

/// Whether `device` can import Chromium's frames: Vulkan, with what wgpu-hal enables when the driver has it.
pub(super) fn imports(device: &wgpu::Device) -> bool {
    // SAFETY: the guard is only read, and dropped before the device is used again.
    unsafe { device.as_hal::<Vulkan>() }.is_some_and(|hal| has_dmabuf_extensions(hal.enabled_device_extensions()))
}

fn has_dmabuf_extensions(enabled: &[&CStr]) -> bool {
    [ash::khr::external_memory_fd::NAME, ash::ext::external_memory_dma_buf::NAME, ash::ext::image_drm_format_modifier::NAME]
        .iter()
        .all(|name| enabled.contains(name))
}

fn formats(format: cef_color_type_t) -> Option<(wgpu::TextureFormat, vk::Format)> {
    match format {
        cef_color_type_t::CEF_COLOR_TYPE_BGRA_8888 => Some((wgpu::TextureFormat::Bgra8Unorm, vk::Format::B8G8R8A8_UNORM)),
        cef_color_type_t::CEF_COLOR_TYPE_RGBA_8888 => Some((wgpu::TextureFormat::Rgba8Unorm, vk::Format::R8G8B8A8_UNORM)),
        _ => None,
    }
}

/// Copies the frame in `info` into a texture of the app's, waiting for the copy.
///
/// # Safety
///
/// Call within the `on_accelerated_paint` that handed over `info`, while its DMA-BUF stays valid. `queue` must be
/// `device`'s, on the same GPU and driver as Chromium's.
pub(super) unsafe fn import(info: &AcceleratedPaintInfo, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<wgpu::Texture, String> {
    let frame = Frame::of(info);
    frame.validate_planes()?;
    let max = device.limits().max_texture_dimension_2d;
    if frame.width > max || frame.height > max {
        return Err(format!("DMA-BUF dimensions {}x{} exceed the device limit of {max}", frame.width, frame.height));
    }
    if !imports(device) {
        return Err("the device can't import DMA-BUFs".into());
    }
    // SAFETY: as this function's.
    unsafe { frame.import(device, queue) }
}

struct Plane {
    fd: RawFd,
    stride: u32,
    offset: u64,
}

/// CEF's frame, borrowed: its fds stay CEF's.
struct Frame {
    planes: Vec<Plane>,
    format: cef_color_type_t,
    modifier: u64,
    width: u32,
    height: u32,
}

impl Frame {
    fn of(info: &AcceleratedPaintInfo) -> Self {
        let planes = info
            .planes
            .get(..info.plane_count as usize)
            .unwrap_or_default()
            .iter()
            .map(|plane| Plane { fd: plane.fd, stride: plane.stride, offset: plane.offset })
            .collect();
        Self {
            planes,
            format: *info.format.as_ref(),
            modifier: info.modifier,
            width: info.extra.coded_size.width as u32,
            height: info.extra.coded_size.height as u32,
        }
    }

    fn validate_planes(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.planes.is_empty() {
            return Err("invalid DMA-BUF dimensions or plane count".into());
        }
        // Auxiliary planes must share the allocation bound to the image.
        let mut allocation = None;
        for plane in &self.planes {
            if plane.fd < 0 || plane.stride == 0 {
                return Err("invalid DMA-BUF descriptor or stride".into());
            }
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: fstat writes the stat only into the buffer it's given.
            if unsafe { libc::fstat(plane.fd, stat.as_mut_ptr()) } != 0 {
                return Err(format!("invalid DMA-BUF descriptor: {}", std::io::Error::last_os_error()));
            }
            // SAFETY: fstat succeeded, so it filled the stat.
            let stat = unsafe { stat.assume_init() };
            let identity = (stat.st_dev, stat.st_ino);
            if allocation.is_some_and(|allocation| allocation != identity) {
                return Err("DMA-BUF planes backed by separate allocations require disjoint image bindings".into());
            }
            allocation = Some(identity);
        }
        Ok(())
    }

    /// # Safety
    ///
    /// As [`import`]'s, with the planes validated.
    unsafe fn import(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<wgpu::Texture, String> {
        let (format, _) = formats(self.format).ok_or_else(|| unsupported(self.format))?;
        let size = wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 };

        let (hal_texture, external_queue_family) = {
            // SAFETY: the guard lives only in this block.
            let hal_device = unsafe { device.as_hal::<Vulkan>() }.ok_or("the device isn't Vulkan")?;
            let external_queue_family = if hal_device.enabled_device_extensions().contains(&ash::ext::queue_family_foreign::NAME) {
                vk::QUEUE_FAMILY_FOREIGN_EXT
            } else {
                vk::QUEUE_FAMILY_EXTERNAL
            };
            // SAFETY: the planes were validated, and the DMA-BUF stays valid for this call.
            let mut imported = unsafe { self.create_image(&hal_device) }?;
            // SAFETY: the image was made on this device for this descriptor, with its memory bound.
            let texture = unsafe {
                hal_device.texture_from_raw(
                    imported.image,
                    &wgpu::hal::TextureDescriptor {
                        label: Some("CEF DMA-BUF callback texture"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUses::COPY_SRC | wgpu::TextureUses::RESOURCE,
                        memory_flags: wgpu::hal::MemoryFlags::empty(),
                        texture_binding_view_dimension: None,
                        view_formats: vec![],
                    },
                    None,
                    wgpu::hal::vulkan::TextureMemory::Dedicated(imported.memory),
                )
            };
            imported.image = vk::Image::null();
            imported.memory = vk::DeviceMemory::null();
            (texture, external_queue_family)
        };

        // SAFETY: the texture is this device's and matches the descriptor; Chromium drew the frame, so its contents
        // are defined, in GENERAL, which EXTERNAL_TEXTURE_STATE maps to.
        let source = unsafe {
            device.create_texture_from_hal::<Vulkan>(
                hal_texture,
                &wgpu::TextureDescriptor {
                    label: Some("CEF DMA-BUF callback texture"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
                    texture_binding_view_dimension: None,
                    view_formats: &[],
                },
                EXTERNAL_TEXTURE_STATE,
                true,
            )
        };
        copy_to_owned(device, queue, source, external_queue_family)
    }

    /// # Safety
    ///
    /// The planes must be validated, and their fds valid for this call.
    unsafe fn create_image(&self, hal_device: &<Vulkan as wgpu::hal::Api>::Device) -> Result<ImportedImage, String> {
        let device = hal_device.raw_device();
        let plane_layouts: Vec<_> =
            self.planes.iter().map(|plane| vk::SubresourceLayout { offset: plane.offset, row_pitch: u64::from(plane.stride), ..Default::default() }).collect();
        let mut modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default().drm_format_modifier(self.modifier).plane_layouts(&plane_layouts);
        let mut external_memory = vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let (_, vk_format) = formats(self.format).ok_or_else(|| unsupported(self.format))?;
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk_format)
            .extent(vk::Extent3D { width: self.width, height: self.height, depth: 1 })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .push_next(&mut modifier)
            .push_next(&mut external_memory);

        // SAFETY: a valid create info on wgpu's live device.
        let image = unsafe { device.create_image(&image_info, None) }.map_err(|e| vulkan_error("create DMA-BUF image", e))?;
        let mut imported = ImportedImage { device: device.clone(), image, memory: vk::DeviceMemory::null() };
        // SAFETY: the image was just made on this device.
        let requirements = unsafe { device.get_image_memory_requirements(image) };

        // Vulkan takes ownership of the fd only if allocation succeeds, so it gets a duplicate: CEF keeps its own.
        // SAFETY: CEF keeps the fd open for this call.
        let fd =
            unsafe { BorrowedFd::borrow_raw(self.planes[0].fd) }.try_clone_to_owned().map_err(|e| format!("failed to duplicate DMA-BUF descriptor: {e}"))?;
        let external_fd = ash::khr::external_memory_fd::Device::new(hal_device.shared_instance().raw_instance(), device);
        let mut fd_properties = vk::MemoryFdPropertiesKHR::default();
        // SAFETY: the extension is enabled (`imports`), and the fd is a DMA-BUF's.
        unsafe { external_fd.get_memory_fd_properties(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT, fd.as_raw_fd(), &mut fd_properties) }
            .map_err(|e| vulkan_error("query DMA-BUF memory properties", e))?;
        // SAFETY: the physical device is the one wgpu's device was made on.
        let memory_properties = unsafe { hal_device.shared_instance().raw_instance().get_physical_device_memory_properties(hal_device.raw_physical_device()) };
        let memory_type_index =
            find_memory_type_index(requirements.memory_type_bits & fd_properties.memory_type_bits, vk::MemoryPropertyFlags::empty(), &memory_properties)
                .ok_or("failed to find a compatible memory type for DMA-BUF")?;

        let mut import_fd = vk::ImportMemoryFdInfoKHR::default().handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT).fd(fd.as_raw_fd());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let allocate_info = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type_index)
            .push_next(&mut import_fd)
            .push_next(&mut dedicated);
        // SAFETY: a valid allocate info importing the duplicated fd, dedicated to the image.
        imported.memory = unsafe { device.allocate_memory(&allocate_info, None) }.map_err(|e| vulkan_error("import DMA-BUF memory", e))?;
        let _ = fd.into_raw_fd();

        // SAFETY: the memory was allocated for this image's requirements.
        unsafe { device.bind_image_memory(image, imported.memory, 0) }.map_err(|e| vulkan_error("bind DMA-BUF memory", e))?;
        Ok(imported)
    }
}

/// Owns a partial import until wgpu-hal takes both Vulkan objects.
struct ImportedImage {
    device: ash::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
}

impl Drop for ImportedImage {
    fn drop(&mut self) {
        // SAFETY: both are this device's, unused by any submitted work, and null once handed to wgpu-hal.
        unsafe {
            if self.image != vk::Image::null() {
                self.device.destroy_image(self.image, None);
            }
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}

fn find_memory_type_index(type_filter: u32, properties: vk::MemoryPropertyFlags, memory: &vk::PhysicalDeviceMemoryProperties) -> Option<u32> {
    (0..memory.memory_type_count).find(|&i| (type_filter & (1 << i)) != 0 && memory.memory_types[i as usize].property_flags.contains(properties))
}

/// Copies `source` into a texture of the app's, taking it from `external_queue_family` and handing it back.
///
/// `source` must be an initialized single-layer, single-mip colour image in GENERAL, owned by
/// `external_queue_family`, whose wgpu tracker starts in EXTERNAL_TEXTURE_STATE. The producer must not touch it until
/// this returns.
fn copy_to_owned(device: &wgpu::Device, queue: &wgpu::Queue, source: wgpu::Texture, external_queue_family: u32) -> Result<wgpu::Texture, String> {
    // SAFETY: both are Vulkan (checked by the caller), and the guards are dropped at the end of the block.
    let (raw_device, local_queue_family, image) = unsafe {
        let hal_device = device.as_hal::<Vulkan>().ok_or("the device isn't Vulkan")?;
        let hal_texture = source.as_hal::<Vulkan>().ok_or("the texture isn't Vulkan")?;
        (hal_device.raw_device().clone(), hal_device.queue_family_index(), hal_texture.raw_handle())
    };

    let destination = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("CEF owned Vulkan frame"),
        size: source.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: source.format(),
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
        texture_binding_view_dimension: None,
        view_formats: &[],
    });

    // wgpu requires separate encoders for raw and tracked commands.
    let acquire = ownership_transfer(device, &raw_device, image, external_queue_family, local_queue_family, true)?;
    let mut copy = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("CEF Vulkan frame copy") });
    copy.copy_texture_to_texture(source.as_image_copy(), destination.as_image_copy(), source.size());
    copy.transition_resources(std::iter::empty(), std::iter::once(wgpu::TextureTransition { texture: &source, selector: None, state: EXTERNAL_TEXTURE_STATE }));
    let release = ownership_transfer(device, &raw_device, image, local_queue_family, external_queue_family, false)?;
    let submission = queue.submit([acquire, copy.finish(), release]).ok_or("the CEF frame copy wasn't submitted")?;
    wait_for_copy(device, submission)?;
    Ok(destination)
}

fn ownership_transfer(
    device: &wgpu::Device,
    raw_device: &ash::Device,
    image: vk::Image,
    from_queue_family: u32,
    to_queue_family: u32,
    acquire: bool,
) -> Result<wgpu::CommandBuffer, String> {
    let label = if acquire { "CEF Vulkan ownership acquire" } else { "CEF Vulkan ownership release" };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });
    let barrier = vk::ImageMemoryBarrier::default()
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })
        .src_queue_family_index(from_queue_family)
        .dst_queue_family_index(to_queue_family)
        // GENERAL both sides, to keep wgpu's layout tracking right.
        .old_layout(vk::ImageLayout::GENERAL)
        .new_layout(vk::ImageLayout::GENERAL)
        .src_access_mask(if acquire { vk::AccessFlags::empty() } else { vk::AccessFlags::MEMORY_READ })
        .dst_access_mask(if acquire { vk::AccessFlags::MEMORY_READ } else { vk::AccessFlags::empty() });
    let (src_stage, dst_stage) = if acquire {
        (vk::PipelineStageFlags::TOP_OF_PIPE, vk::PipelineStageFlags::ALL_COMMANDS)
    } else {
        (vk::PipelineStageFlags::ALL_COMMANDS, vk::PipelineStageFlags::BOTTOM_OF_PIPE)
    };
    // SAFETY: the barrier is recorded into this encoder's open Vulkan command buffer, on an image of this device.
    unsafe {
        encoder.as_hal_mut::<Vulkan, _, _>(|hal_encoder| {
            let hal_encoder = hal_encoder.ok_or("failed to record Vulkan external ownership transfer")?;
            raw_device.cmd_pipeline_barrier(hal_encoder.raw_handle(), src_stage, dst_stage, vk::DependencyFlags::empty(), &[], &[], &[barrier]);
            Ok::<_, String>(())
        })?;
    }
    Ok(encoder.finish())
}

fn wait_for_copy(device: &wgpu::Device, submission: wgpu::SubmissionIndex) -> Result<(), String> {
    loop {
        match device.poll(wgpu::PollType::Wait { submission_index: Some(submission.clone()), timeout: None }) {
            Ok(_) => return Ok(()),
            // CEF must not reuse the source while the copy is in flight.
            Err(wgpu::PollError::Timeout) => continue,
            Err(e) => return Err(format!("failed to wait for CEF frame copy: {e}")),
        }
    }
}

fn unsupported(format: cef_color_type_t) -> String {
    format!("unsupported texture format: {format:?}")
}

fn vulkan_error(operation: &str, error: vk::Result) -> String {
    format!("failed to {operation}: {error:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn frame(planes: &[(RawFd, u32)]) -> Frame {
        Frame {
            planes: planes.iter().map(|&(fd, stride)| Plane { fd, stride, offset: 0 }).collect(),
            format: cef_color_type_t::CEF_COLOR_TYPE_BGRA_8888,
            modifier: 0,
            width: 800,
            height: 600,
        }
    }

    #[test]
    fn chromium_frames_map_to_the_same_layout_in_wgpu_and_vulkan() {
        let bgra = formats(cef_color_type_t::CEF_COLOR_TYPE_BGRA_8888);
        let rgba = formats(cef_color_type_t::CEF_COLOR_TYPE_RGBA_8888);
        assert_eq!(bgra, Some((wgpu::TextureFormat::Bgra8Unorm, vk::Format::B8G8R8A8_UNORM)));
        assert_eq!(rgba, Some((wgpu::TextureFormat::Rgba8Unorm, vk::Format::R8G8B8A8_UNORM)));
        assert_eq!(formats(cef_color_type_t::CEF_COLOR_TYPE_NUM_VALUES), None);
    }

    #[test]
    fn a_device_imports_only_with_every_dmabuf_extension() {
        let all = [ash::khr::external_memory_fd::NAME, ash::ext::external_memory_dma_buf::NAME, ash::ext::image_drm_format_modifier::NAME];
        assert!(has_dmabuf_extensions(&all));
        assert!(has_dmabuf_extensions(&[ash::khr::swapchain::NAME, all[2], all[0], all[1]]));
        for missing in 0..all.len() {
            let some: Vec<_> = all.iter().enumerate().filter(|&(i, _)| i != missing).map(|(_, name)| *name).collect();
            assert!(!has_dmabuf_extensions(&some), "without {:?}", all[missing]);
        }
    }

    #[test]
    fn planes_of_one_allocation_pass() {
        let file = File::open("/dev/null").unwrap();
        let again = file.try_clone().unwrap();
        assert_eq!(frame(&[(file.as_raw_fd(), 3200), (again.as_raw_fd(), 64)]).validate_planes(), Ok(()));
    }

    #[test]
    fn planes_of_separate_allocations_fail() {
        let (a, b) = (File::open("/dev/null").unwrap(), File::open("/dev/zero").unwrap());
        assert!(frame(&[(a.as_raw_fd(), 3200), (b.as_raw_fd(), 3200)]).validate_planes().is_err());
    }

    #[test]
    fn a_frame_without_size_planes_stride_or_an_open_fd_fails() {
        let file = File::open("/dev/null").unwrap();
        let fd = file.as_raw_fd();
        assert!(frame(&[]).validate_planes().is_err());
        assert!(frame(&[(-1, 3200)]).validate_planes().is_err());
        assert!(frame(&[(fd, 0)]).validate_planes().is_err());
        assert!(Frame { width: 0, ..frame(&[(fd, 3200)]) }.validate_planes().is_err());
        assert!(Frame { height: 0, ..frame(&[(fd, 3200)]) }.validate_planes().is_err());
    }

    #[test]
    fn only_the_planes_chromium_counts_are_read() {
        let mut info = AcceleratedPaintInfo { plane_count: 2, ..Default::default() };
        info.planes[0].fd = 7;
        info.planes[1].fd = 8;
        info.planes[2].fd = 9;
        assert_eq!(Frame::of(&info).planes.iter().map(|p| p.fd).collect::<Vec<_>>(), [7, 8]);
        assert!(Frame::of(&AcceleratedPaintInfo { plane_count: 5, ..Default::default() }).planes.is_empty());
        assert!(Frame::of(&AcceleratedPaintInfo { plane_count: -1, ..Default::default() }).planes.is_empty());
    }
}
