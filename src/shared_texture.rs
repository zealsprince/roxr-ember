//! Drawing straight into the GPU texture rox lends, written from rox's
//! renderers guide ("A GPU texture"). rox makes the image in the window that
//! shows the target, exports its memory as an opaque fd and names the
//! image's create info in hello. Ember makes the same image on its own
//! device, imports the memory into it, and wraps it for wgpu, so the draw's
//! last pass writes the pixels rox samples with no readback and no slot.
//!
//! wgpu has no import of its own, so this goes through wgpu-hal to the raw
//! Vulkan objects, with the `ash` wgpu-hal itself uses. Every unsafe block
//! in Ember that touches Vulkan is in this file.
//!
//! An opaque fd means something only to the same driver on the same
//! device, so the device is chosen by the UUIDs hello carries, before
//! anything else is made. Any step that doesn't hold leaves the session on
//! the slots, which rox always lends too.

use ash::vk;
use wgpu::hal::api::Vulkan;

use crate::gpu::Gpu;
use crate::wire::TextureHello;

/// `VK_FORMAT_R8G8B8A8_UNORM`, the image's format, and
/// `VK_FORMAT_R8G8B8A8_SRGB`, the view rox samples it through.
const UNORM: i32 = 37;
const SRGB: i32 = 43;

/// `VK_IMAGE_LAYOUT_GENERAL`, which rox keeps the image in.
const GENERAL: i32 = 1;

/// The image as wgpu sees it, and what the per-frame barriers need.
pub struct Lent {
    _texture: wgpu::Texture,
    /// The `Rgba8Unorm` view the post pass stores into.
    pub view: wgpu::TextureView,
    image: vk::Image,
    device: ash::Device,
    family: u32,
}

/// hello's two UUIDs as bytes.
fn uuids(hello: &TextureHello) -> Result<([u8; 16], [u8; 16]), String> {
    let bytes = |text: &str| -> Option<[u8; 16]> {
        if text.len() != 32 || !text.is_ascii() {
            return None;
        }

        let mut out = [0u8; 16];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(out)
    };

    match (bytes(&hello.device_uuid), bytes(&hello.driver_uuid)) {
        (Some(device), Some(driver)) => Ok((device, driver)),
        _ => Err("hello's texture UUIDs aren't 32 hex digits".into()),
    }
}

/// A Vulkan adapter's device and driver UUIDs, from
/// `VkPhysicalDeviceIDProperties`.
fn adapter_uuids(adapter: &wgpu::Adapter) -> Option<([u8; 16], [u8; 16])> {
    // SAFETY: the hal adapter is only read, and its physical device and
    // instance outlive this call, held by `adapter`.
    let hal = unsafe { adapter.as_hal::<Vulkan>() }?;
    let instance = hal.shared_instance();

    // vkGetPhysicalDeviceProperties2 is Vulkan 1.1, on the instance and
    // the device both.
    let device_api = hal.physical_device_capabilities().properties().api_version;
    if instance.instance_api_version() < vk::API_VERSION_1_1 || device_api < vk::API_VERSION_1_1 {
        return None;
    }

    let mut id = vk::PhysicalDeviceIDProperties::default();
    {
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
        // SAFETY: a query into structs owned here, on a physical device
        // of this instance, both at Vulkan 1.1 or later.
        unsafe {
            instance
                .raw_instance()
                .get_physical_device_properties2(hal.raw_physical_device(), &mut properties)
        };
    }
    Some((id.device_uuid, id.driver_uuid))
}

/// The Vulkan adapter whose device and driver UUIDs are hello's, if it
/// can import the texture.
pub fn adapter(instance: &wgpu::Instance, hello: &TextureHello) -> Result<wgpu::Adapter, String> {
    let wanted = uuids(hello)?;

    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|adapter| adapter_uuids(adapter) == Some(wanted))
        .ok_or_else(|| {
            format!(
                "no Vulkan device here has rox's device {} and driver {}",
                hello.device_uuid, hello.driver_uuid
            )
        })?;

    // The import needs the fd extension, and the view format list from
    // Vulkan 1.2 or its extension. wgpu-hal turns both on when the device
    // has them.
    // SAFETY: the hal adapter is only read.
    let importable = unsafe { adapter.as_hal::<Vulkan>() }.map(|hal| {
        let caps = hal.physical_device_capabilities();
        let fd = caps.supports_extension(ash::khr::external_memory_fd::NAME);
        let list = caps.properties().api_version >= vk::API_VERSION_1_2
            || caps.supports_extension(ash::khr::image_format_list::NAME);
        (fd, list)
    });
    match importable {
        Some((true, true)) => Ok(adapter),
        Some((false, _)) => Err("the device has no VK_KHR_external_memory_fd".into()),
        Some((_, false)) => {
            Err("the device has neither Vulkan 1.2 nor VK_KHR_image_format_list".into())
        }
        None => Err("the adapter isn't on Vulkan".into()),
    }
}

/// Checks hello's image is one Ember can draw into: the target's size, the
/// format and view the guide names, storage among its usages, and the
/// layout rox keeps it in.
fn check(hello: &TextureHello, width: u32, height: u32) -> Result<(), String> {
    if (hello.width, hello.height) != (width, height) {
        return Err(format!(
            "the texture is {}x{}, the target {width}x{height}",
            hello.width, hello.height
        ));
    }
    if hello.handle_type != "opaque-fd" {
        return Err(format!("the texture's handle is {}", hello.handle_type));
    }
    if hello.format != UNORM || !hello.view_formats.contains(&SRGB) {
        return Err(format!(
            "the texture's format is {} with views {:?}, not R8G8B8A8_UNORM with an sRGB view",
            hello.format, hello.view_formats
        ));
    }

    // wgpu-hal takes view formats only on an image made with this flag.
    if !vk::ImageCreateFlags::from_raw(hello.flags).contains(vk::ImageCreateFlags::MUTABLE_FORMAT) {
        return Err(format!(
            "the texture's flags {:#x} aren't MUTABLE_FORMAT",
            hello.flags
        ));
    }

    let usage = vk::ImageUsageFlags::from_raw(hello.usage);
    if !usage.contains(vk::ImageUsageFlags::STORAGE) {
        return Err(format!(
            "the texture's usage {:#x} has no storage",
            hello.usage
        ));
    }
    if hello.layout != GENERAL {
        return Err(format!(
            "the texture's layout is {}, not GENERAL",
            hello.layout
        ));
    }
    Ok(())
}

/// The wgpu usages a Vulkan usage gives.
fn usages(usage: vk::ImageUsageFlags) -> (wgpu::TextureUsages, wgpu::TextureUses) {
    let pairs = [
        (
            vk::ImageUsageFlags::TRANSFER_SRC,
            wgpu::TextureUsages::COPY_SRC,
            wgpu::TextureUses::COPY_SRC,
        ),
        (
            vk::ImageUsageFlags::TRANSFER_DST,
            wgpu::TextureUsages::COPY_DST,
            wgpu::TextureUses::COPY_DST,
        ),
        (
            vk::ImageUsageFlags::SAMPLED,
            wgpu::TextureUsages::TEXTURE_BINDING,
            wgpu::TextureUses::RESOURCE,
        ),
        (
            vk::ImageUsageFlags::STORAGE,
            wgpu::TextureUsages::STORAGE_BINDING,
            wgpu::TextureUses::STORAGE_READ_ONLY
                | wgpu::TextureUses::STORAGE_WRITE_ONLY
                | wgpu::TextureUses::STORAGE_READ_WRITE,
        ),
        (
            vk::ImageUsageFlags::COLOR_ATTACHMENT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
            wgpu::TextureUses::COLOR_TARGET,
        ),
    ];

    pairs
        .iter()
        .filter(|(flag, _, _)| usage.contains(*flag))
        .fold(
            (wgpu::TextureUsages::empty(), wgpu::TextureUses::empty()),
            |(usages, uses), &(_, usage, used)| (usages | usage, uses | used),
        )
}

/// Imports the texture hello describes, on `gpu`'s device, which has to be
/// the one [`adapter`] chose.
pub fn import(gpu: &Gpu, hello: &TextureHello, width: u32, height: u32) -> Result<Lent, String> {
    check(hello, width, height)?;
    let usage = vk::ImageUsageFlags::from_raw(hello.usage);
    let (wgpu_usage, hal_usage) = usages(usage);

    let (raw, family, image, hal_texture) = {
        // SAFETY: the hal device is used only to make and wrap the image
        // below, and lives as long as `gpu.device`.
        let hal = unsafe { gpu.device.as_hal::<Vulkan>() }.ok_or("the device isn't on Vulkan")?;

        // `adapter` checked the device has it, and wgpu-hal turns it on
        // when it does.
        if !hal
            .enabled_device_extensions()
            .contains(&ash::khr::external_memory_fd::NAME)
        {
            return Err("the device didn't turn on VK_KHR_external_memory_fd".into());
        }

        let raw = hal.raw_device().clone();
        let (image, memory) = make_image(&raw, hello)?;

        let desc = wgpu::hal::TextureDescriptor {
            label: Some("rox's texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: hal_usage,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![wgpu::TextureFormat::Rgba8UnormSrgb],
        };

        // SAFETY: the image was made just above from hello's create info,
        // which is `desc`: 2D, one mip and layer, Rgba8Unorm with an sRGB
        // view under MUTABLE_FORMAT. wgpu-hal takes the image and its
        // dedicated memory and frees both when the texture goes.
        let texture = unsafe {
            hal.texture_from_raw(
                image,
                &desc,
                None,
                wgpu::hal::vulkan::TextureMemory::Dedicated(memory),
            )
        };
        (raw, hal.queue_family_index(), image, texture)
    };

    // SAFETY: the texture is this device's, made to `desc` with the same
    // size, format, usages and view formats as the descriptor here. rox
    // left it in GENERAL, which is the layout wgpu gives storage use, so
    // its first state is storage and wgpu won't move it out of UNDEFINED
    // and throw rox's ownership handover away.
    let texture = unsafe {
        gpu.device.create_texture_from_hal::<Vulkan>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("rox's texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu_usage,
                view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
            },
            wgpu::TextureUses::STORAGE_READ_WRITE,
        )
    };
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(wgpu::TextureFormat::Rgba8Unorm),
        usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
        ..Default::default()
    });

    Ok(Lent {
        _texture: texture,
        view,
        image,
        device: raw,
        family,
    })
}

/// Makes the image from hello's create info and imports rox's memory into
/// it: the guide's "Importing it", steps 3 to 5.
fn make_image(
    device: &ash::Device,
    hello: &TextureHello,
) -> Result<(vk::Image, vk::DeviceMemory), String> {
    let view_formats: Vec<vk::Format> = hello
        .view_formats
        .iter()
        .map(|&f| vk::Format::from_raw(f))
        .collect();
    let mut list = vk::ImageFormatListCreateInfo::default().view_formats(&view_formats);
    let mut external = vk::ExternalMemoryImageCreateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);
    let info = vk::ImageCreateInfo::default()
        .flags(vk::ImageCreateFlags::from_raw(hello.flags))
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::from_raw(hello.format))
        .extent(vk::Extent3D {
            width: hello.width,
            height: hello.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::from_raw(hello.tiling))
        .usage(vk::ImageUsageFlags::from_raw(hello.usage))
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .push_next(&mut external)
        .push_next(&mut list);

    // SAFETY: a create info built here, every chained struct alive for
    // the call.
    let image = unsafe { device.create_image(&info, None) }
        .map_err(|e| format!("making the image failed: {e}"))?;

    // An image that wants other memory than rox allocated isn't rox's
    // image, and importing into it is undefined.
    // SAFETY: the image was just made on this device.
    let needs = unsafe { device.get_image_memory_requirements(image) };
    if needs.size != hello.allocation_size || needs.memory_type_bits & (1 << hello.memory_type) == 0
    {
        // SAFETY: the image is unbound and used by nothing.
        unsafe { device.destroy_image(image, None) };
        return Err(format!(
            "the image needs {} bytes of types {:#x}, rox allocated {} of type {}",
            needs.size, needs.memory_type_bits, hello.allocation_size, hello.memory_type
        ));
    }

    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
    let mut import = vk::ImportMemoryFdInfoKHR::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD)
        .fd(hello.fd);
    let allocate = vk::MemoryAllocateInfo::default()
        .allocation_size(hello.allocation_size)
        .memory_type_index(hello.memory_type)
        .push_next(&mut import)
        .push_next(&mut dedicated);

    // SAFETY: an allocate info built here, chaining the import of the fd
    // rox lent and the dedicated image, whose requirements were checked
    // against it above.
    let memory = match unsafe { device.allocate_memory(&allocate, None) } {
        Ok(memory) => memory,
        Err(e) => {
            // A failed import leaves the fd this process's to close.
            // SAFETY: the image is unbound; the fd is ours and unused.
            unsafe {
                device.destroy_image(image, None);
                libc::close(hello.fd);
            }
            return Err(format!("importing the memory failed: {e}"));
        }
    };

    // SAFETY: the memory is the image's dedicated allocation, sized to its
    // requirements, bound once at 0.
    if let Err(e) = unsafe { device.bind_image_memory(image, memory, 0) } {
        // SAFETY: neither is in use; the memory owns the fd now.
        unsafe {
            device.free_memory(memory, None);
            device.destroy_image(image, None);
        }
        return Err(format!("binding the memory failed: {e}"));
    }

    Ok((image, memory))
}

impl Lent {
    /// A command buffer that takes the image from rox's side, before the
    /// draw writes it: the guide's "Each frame", step 1.
    pub fn acquire(&self, gpu: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        self.barrier(gpu, true)
    }

    /// One that hands it back once the draw is done, step 3.
    pub fn release(&self, gpu: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        self.barrier(gpu, false)
    }

    /// A queue family ownership barrier between `VK_QUEUE_FAMILY_EXTERNAL`
    /// and this device's queue, GENERAL to GENERAL, alone in a command
    /// buffer of its own: wgpu doesn't let raw commands and its own share
    /// an encoder. The three buffers go in one submit, in order, and a
    /// barrier orders against everything submitted before and after it on
    /// the queue.
    fn barrier(&self, gpu: &Gpu, acquire: bool) -> Result<wgpu::CommandBuffer, String> {
        let (from, to) = if acquire {
            (vk::QUEUE_FAMILY_EXTERNAL, self.family)
        } else {
            (self.family, vk::QUEUE_FAMILY_EXTERNAL)
        };
        let (src_access, dst_access) = if acquire {
            (
                vk::AccessFlags::empty(),
                vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
            )
        } else {
            (vk::AccessFlags::MEMORY_WRITE, vk::AccessFlags::empty())
        };
        let (src_stage, dst_stage) = if acquire {
            (
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::ALL_COMMANDS,
            )
        } else {
            (
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            )
        };

        let barrier = vk::ImageMemoryBarrier::default()
            .src_access_mask(src_access)
            .dst_access_mask(dst_access)
            .old_layout(vk::ImageLayout::GENERAL)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_queue_family_index(from)
            .dst_queue_family_index(to)
            .image(self.image)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some(if acquire { "acquire" } else { "release" }),
            });

        // SAFETY: the encoder is fresh and used for nothing else, the
        // barrier names this device's image, and the command buffer is
        // left open for wgpu to end at finish.
        let recorded = unsafe {
            encoder.as_hal_mut::<Vulkan, _, _>(|hal| {
                let Some(hal) = hal else {
                    return false;
                };
                self.device.cmd_pipeline_barrier(
                    hal.raw_handle(),
                    src_stage,
                    dst_stage,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier],
                );
                true
            })
        };
        if !recorded {
            return Err("the command encoder isn't Vulkan".into());
        }

        Ok(encoder.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello() -> TextureHello {
        TextureHello {
            fd: 5,
            width: 1920,
            height: 1080,
            allocation_size: 8_847_360,
            memory_type: 0,
            handle_type: "opaque-fd".into(),
            format: 37,
            view_formats: vec![43, 37],
            flags: 8,
            usage: 31,
            tiling: 0,
            layout: 1,
            device_uuid: "00000000100000000000000000000000".into(),
            driver_uuid: "414d442d4d4553412d44525600000000".into(),
        }
    }

    #[test]
    fn the_guides_hello_passes_the_checks() {
        assert_eq!(check(&hello(), 1920, 1080), Ok(()));

        let (device, driver) = uuids(&hello()).unwrap();
        assert_eq!(device[4], 0x10);
        assert_eq!(&driver[..8], b"AMD-MESA");
    }

    #[test]
    fn an_image_ember_cant_draw_into_is_refused() {
        assert!(check(&hello(), 1280, 720).is_err());
        assert!(
            check(
                &TextureHello {
                    format: 43,
                    ..hello()
                },
                1920,
                1080
            )
            .is_err()
        );
        assert!(
            check(
                &TextureHello {
                    usage: 31 & !8,
                    ..hello()
                },
                1920,
                1080
            )
            .is_err()
        );
        assert!(
            check(
                &TextureHello {
                    layout: 7,
                    ..hello()
                },
                1920,
                1080
            )
            .is_err()
        );
        assert!(
            uuids(&TextureHello {
                device_uuid: "00".into(),
                ..hello()
            })
            .is_err()
        );
    }

    #[test]
    fn the_usages_carry_over() {
        let (usages, uses) = usages(vk::ImageUsageFlags::from_raw(31));
        assert_eq!(
            usages,
            wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
        );
        assert!(
            uses.contains(wgpu::TextureUses::STORAGE_READ_WRITE | wgpu::TextureUses::COLOR_TARGET)
        );
    }
}
