use wgpu::hal::api::Dx12;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_TYPELESS;

use crate::gpu::Gpu;
use crate::wire::D3dTextureHello;

const TYPELESS: i32 = 27;
const UNORM: i32 = 28;

const UNORDERED_ACCESS: u32 = 0x80;
const SHARED_NTHANDLE: u32 = 0x800;

pub struct Lent {
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

fn luid(hello: &D3dTextureHello) -> Result<[u8; 8], String> {
    let text = &hello.adapter_luid;
    if text.len() != 16 || !text.is_ascii() {
        return Err("hello's adapter_luid isn't 16 hex digits".into());
    }

    let mut out = [0u8; 8];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
            .map_err(|_| "hello's adapter_luid isn't 16 hex digits")?;
    }
    Ok(out)
}

/// The LUID's 8 bytes as they lie in memory, low part first, which is how hello writes them.
pub fn adapter_luid(adapter: &wgpu::Adapter) -> Option<[u8; 8]> {
    // SAFETY: the hal adapter is only read, and `adapter` outlives this call.
    let hal = unsafe { adapter.as_hal::<Dx12>() }?;

    // SAFETY: GetDesc1 fills a plain struct.
    let desc = unsafe { hal.raw_adapter().GetDesc1() }.ok()?;

    let mut bytes = [0u8; 8];
    bytes[..4].copy_from_slice(&desc.AdapterLuid.LowPart.to_le_bytes());
    bytes[4..].copy_from_slice(&desc.AdapterLuid.HighPart.to_le_bytes());
    Some(bytes)
}

/// A shared texture opens only on the adapter that made it, so the adapter must have hello's LUID.
pub fn adapter(
    instance: &wgpu::Instance,
    hello: &D3dTextureHello,
) -> Result<wgpu::Adapter, String> {
    let wanted = luid(hello)?;

    pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12))
        .into_iter()
        .find(|adapter| adapter_luid(adapter) == Some(wanted))
        .ok_or_else(|| {
            format!(
                "no Direct3D 12 adapter here has rox's LUID {}",
                hello.adapter_luid
            )
        })
}

fn check(hello: &D3dTextureHello, width: u32, height: u32) -> Result<(), String> {
    if (hello.width, hello.height) != (width, height) {
        return Err(format!(
            "the texture is {}x{}, the target {width}x{height}",
            hello.width, hello.height
        ));
    }
    if hello.handle_type != "d3d11-texture" {
        return Err(format!("the texture's handle is {}", hello.handle_type));
    }
    if hello.format != TYPELESS || !hello.view_formats.contains(&UNORM) {
        return Err(format!(
            "the texture's format is {} with views {:?}, not R8G8B8A8_TYPELESS with a UNORM view",
            hello.format, hello.view_formats
        ));
    }
    if hello.bind_flags & UNORDERED_ACCESS == 0 {
        return Err(format!(
            "the texture's bind flags {:#x} have no unordered access",
            hello.bind_flags
        ));
    }
    if hello.misc_flags & SHARED_NTHANDLE == 0 {
        return Err(format!(
            "the texture's misc flags {:#x} aren't SHARED_NTHANDLE",
            hello.misc_flags
        ));
    }
    Ok(())
}

/// hello is only rox's word, so the resource that opened is checked for what Ember relies on.
fn check_resource(desc: &D3D12_RESOURCE_DESC, width: u32, height: u32) -> Result<(), String> {
    let shape = (
        desc.Dimension,
        desc.Width,
        desc.Height,
        desc.DepthOrArraySize,
        desc.MipLevels,
        desc.SampleDesc.Count,
    );
    if shape
        != (
            D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            u64::from(width),
            height,
            1,
            1,
            1,
        )
    {
        return Err(format!(
            "the opened resource is {:?} {}x{}, {} layers, {} mips, {} samples, not one 2D {width}x{height} image",
            desc.Dimension,
            desc.Width,
            desc.Height,
            desc.DepthOrArraySize,
            desc.MipLevels,
            desc.SampleDesc.Count
        ));
    }
    if desc.Format != DXGI_FORMAT_R8G8B8A8_TYPELESS {
        return Err(format!(
            "the opened resource's format is {}, not R8G8B8A8_TYPELESS",
            desc.Format.0
        ));
    }
    if !desc
        .Flags
        .contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
    {
        return Err(format!(
            "the opened resource's flags {:#x} don't allow unordered access",
            desc.Flags.0
        ));
    }
    Ok(())
}

pub fn import(gpu: &Gpu, hello: &D3dTextureHello, width: u32, height: u32) -> Result<Lent, String> {
    check(hello, width, height)?;

    let resource: ID3D12Resource = {
        // SAFETY: the hal device only opens the handle, and lives as long as `gpu.device`.
        let hal =
            unsafe { gpu.device.as_hal::<Dx12>() }.ok_or("the device isn't on Direct3D 12")?;

        let mut resource = None;
        // SAFETY: rox duplicated the handle into this process as `hello.handle`. The resource takes a
        // reference of its own, and the handle stays ours whether or not it opens.
        unsafe {
            hal.raw_device()
                .OpenSharedHandle(HANDLE(hello.handle as usize as *mut _), &mut resource)
        }
        .map_err(|e| format!("opening rox's texture failed: {e}"))?;
        resource.ok_or("opening rox's texture gave no resource")?
    };

    // SAFETY: a plain read of the resource's own description.
    let desc = unsafe { resource.GetDesc() };
    check_resource(&desc, width, height)?;

    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };

    // The resource is typeless and wgpu-hal makes every view typed, so Rgba8Unorm stands for the family.
    // SAFETY: the resource was checked above to be one 2D image of this size, one mip and one sample.
    let hal_texture = unsafe {
        wgpu::hal::dx12::Device::texture_from_raw(
            resource,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureDimension::D2,
            size,
            1,
            1,
        )
    };

    // SAFETY: the resource was opened on this device and matches the descriptor. A texture shared
    // with Direct3D 11 is in COMMON when it opens, the state wgpu-hal's PRESENT stands for.
    let texture = unsafe {
        gpu.device.create_texture_from_hal::<Dx12>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("rox's texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::TextureUses::PRESENT,
        )
    };
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(wgpu::TextureFormat::Rgba8Unorm),
        usage: Some(wgpu::TextureUsages::STORAGE_BINDING),
        ..Default::default()
    });

    Ok(Lent { texture, view })
}

impl Lent {
    /// Direct3D 12 can't promote a texture out of COMMON into unordered access on its own.
    pub fn acquire(&self, gpu: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        Ok(self.transition(gpu, "acquire", wgpu::TextureUses::STORAGE_READ_WRITE))
    }

    /// Back to COMMON, the one state a texture another API reads may be left in, since Direct3D 11
    /// keeps no states to agree with.
    pub fn release(&self, gpu: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        Ok(self.transition(gpu, "release", wgpu::TextureUses::PRESENT))
    }

    fn transition(&self, gpu: &Gpu, label: &str, state: wgpu::TextureUses) -> wgpu::CommandBuffer {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });

        encoder.transition_resources(
            std::iter::empty::<wgpu::BufferTransition<&wgpu::Buffer>>(),
            std::iter::once(wgpu::TextureTransition {
                texture: &self.texture,
                selector: None,
                state,
            }),
        );
        encoder.finish()
    }
}

/// rox's side played here: a Direct3D 11 texture made as `register_external_texture` makes it
/// (rox's `patches/gpui/f8-windows-external-textures.patch`), shared by NT handle and read back
/// through Direct3D 11 the way rox samples it.
#[cfg(test)]
mod tests {
    use super::*;

    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    use windows::Win32::Graphics::Dxgi::{
        DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIAdapter, IDXGIResource1,
    };
    use windows::core::{Interface, PCWSTR};

    use crate::camera::Camera;
    use crate::drive::Drive;
    use crate::fields::Fields;
    use crate::mode::Mode;
    use crate::readback::padded_row;
    use crate::render::Render;
    use crate::sim::{Sim, Tuning};

    const CELLS: u32 = 96;
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];

    struct Host {
        context: ID3D11DeviceContext,
        device: ID3D11Device,
        texture: ID3D11Texture2D,
        handle: HANDLE,
        luid: String,
        width: u32,
        height: u32,
    }

    impl Host {
        /// On the adapter wgpu lists first for Direct3D 12, so Ember's LUID search has one to find.
        fn new(width: u32, height: u32) -> Host {
            let instance = dx12();
            let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12))
                .into_iter()
                .next()
                .expect("a Direct3D 12 adapter");
            let luid: String = adapter_luid(&adapter)
                .expect("the adapter's LUID")
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            // SAFETY: the hal adapter is only read, and the DXGI adapter is a new reference to it.
            let dxgi: IDXGIAdapter = unsafe { adapter.as_hal::<Dx12>() }
                .expect("a Direct3D 12 adapter")
                .raw_adapter()
                .cast()
                .expect("an IDXGIAdapter");

            let mut device = None;
            let mut context = None;
            // SAFETY: both outputs are written by the call and checked after.
            unsafe {
                D3D11CreateDevice(
                    &dxgi,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    Default::default(),
                    D3D11_CREATE_DEVICE_FLAG(0),
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            }
            .expect("a Direct3D 11 device");
            let (device, context): (ID3D11Device, _) = (device.unwrap(), context.unwrap());

            // rox lends a texture only where the driver can share a typeless one with unordered access.
            let mut options = D3D11_FEATURE_DATA_D3D11_OPTIONS::default();
            // SAFETY: the pointer and size describe `options`.
            unsafe {
                device.CheckFeatureSupport(
                    D3D11_FEATURE_D3D11_OPTIONS,
                    &mut options as *mut _ as _,
                    std::mem::size_of::<D3D11_FEATURE_DATA_D3D11_OPTIONS>() as u32,
                )
            }
            .expect("Direct3D 11 options");
            assert!(
                options.ExtendedResourceSharing.as_bool(),
                "rox wouldn't lend a texture on this driver"
            );

            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_TYPELESS,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0
                    | D3D11_BIND_RENDER_TARGET.0
                    | D3D11_BIND_UNORDERED_ACCESS.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
                    as u32,
            };

            // Filled before Ember sees it, so a frame Ember never wrote can't pass for one it did.
            let fill: Vec<u8> = MAGENTA.repeat((width * height) as usize);
            let initial = D3D11_SUBRESOURCE_DATA {
                pSysMem: fill.as_ptr().cast(),
                SysMemPitch: width * 4,
                SysMemSlicePitch: 0,
            };
            let mut texture = None;
            // SAFETY: the description is whole, `fill` outlives the call, and `texture` is written by it.
            unsafe { device.CreateTexture2D(&desc, Some(&initial), Some(&mut texture)) }
                .expect("the shared texture");
            let texture = texture.unwrap();

            let resource: IDXGIResource1 = texture.cast().expect("an IDXGIResource1");
            // SAFETY: no name and no security attributes, read and write as rox makes it.
            let handle = unsafe {
                resource.CreateSharedHandle(
                    None,
                    DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                    PCWSTR::null(),
                )
            }
            .expect("the shared handle");

            Host {
                context,
                device,
                texture,
                handle,
                luid,
                width,
                height,
            }
        }

        fn hello(&self) -> D3dTextureHello {
            D3dTextureHello {
                handle: self.handle.0 as u64,
                width: self.width,
                height: self.height,
                handle_type: "d3d11-texture".into(),
                format: 27,
                view_formats: vec![29, 28],
                bind_flags: 168,
                misc_flags: 2050,
                adapter_luid: self.luid.clone(),
            }
        }

        /// The texture's rows, packed, through a staging copy on rox's device.
        fn read(&self) -> Vec<u8> {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: GetDesc fills a plain struct.
            unsafe { self.texture.GetDesc(&mut desc) };
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;

            let mut staging = None;
            // SAFETY: a whole description and an output written by the call.
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut staging)) }
                .expect("a staging texture");
            let staging = staging.unwrap();

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: both textures are this device's and alike in shape and format family. Map waits
            // for the copy, and the rows are read inside the mapping before Unmap.
            unsafe {
                self.context.CopyResource(&staging, &self.texture);
                self.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .expect("the staging map");

                let row = (self.width * 4) as usize;
                let rows = (0..self.height as usize).flat_map(|y| {
                    std::slice::from_raw_parts(
                        mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize),
                        row,
                    )
                    .to_vec()
                });
                let pixels = rows.collect();
                self.context.Unmap(&staging, 0);
                pixels
            }
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            // SAFETY: the handle CreateSharedHandle gave, closed once.
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }

    fn dx12() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
        })
    }

    fn ember(host: &Host) -> Gpu {
        let adapter = adapter(&dx12(), &host.hello()).expect("the adapter with rox's LUID");
        Gpu::from_adapter(&adapter).expect("a device").0
    }

    fn read_slot(gpu: &Gpu, buffer: &wgpu::Buffer, (width, height): (u32, u32)) -> Vec<u8> {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.expect("map"));
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");

        let pixels = {
            let data = slice.get_mapped_range().expect("mapped");
            let row = (width * 4) as usize;
            data.chunks_exact(padded_row(width) as usize)
                .take(height as usize)
                .flat_map(|line| line[..row].to_vec())
                .collect()
        };
        buffer.unmap();
        pixels
    }

    /// The top-left `width` by `height` of a packed image `stride` pixels wide.
    fn corner(pixels: &[u8], stride: u32, (width, height): (u32, u32)) -> Vec<u8> {
        pixels
            .chunks_exact(stride as usize * 4)
            .take(height as usize)
            .flat_map(|row| row[..width as usize * 4].to_vec())
            .collect()
    }

    #[test]
    fn every_size_imports() {
        for (width, height) in [(1, 1), (321, 179), (1920, 1080), (3840, 2160)] {
            let host = Host::new(width, height);
            let gpu = ember(&host);
            let lent = import(&gpu, &host.hello(), width, height);
            assert!(lent.is_ok(), "{width}x{height}: {:?}", lent.err());
        }
    }

    #[test]
    fn what_ember_cant_open_is_refused() {
        let host = Host::new(64, 32);
        let gpu = ember(&host);

        assert!(import(&gpu, &host.hello(), 64, 33).is_err());
        assert!(
            import(
                &gpu,
                &D3dTextureHello {
                    handle: 0,
                    ..host.hello()
                },
                64,
                32
            )
            .is_err()
        );
        assert!(
            import(
                &gpu,
                &D3dTextureHello {
                    bind_flags: 40,
                    ..host.hello()
                },
                64,
                32
            )
            .is_err()
        );
        assert!(
            adapter(
                &dx12(),
                &D3dTextureHello {
                    adapter_luid: "ffffffffffffffff".into(),
                    ..host.hello()
                }
            )
            .is_err()
        );
        assert!(
            adapter(
                &dx12(),
                &D3dTextureHello {
                    adapter_luid: "12".into(),
                    ..host.hello()
                }
            )
            .is_err()
        );
    }

    /// The same frame drawn into the slots and into rox's texture, read back on rox's device.
    #[test]
    fn the_texture_shows_what_the_slots_would() {
        let (width, height) = (160, 96);
        let host = Host::new(width, height);
        let gpu = ember(&host);
        let lent = import(&gpu, &host.hello(), width, height).expect("the import");

        let mut fields = Fields::sized(&gpu, CELLS);
        let mut sim = Sim::sized(&gpu, Tuning::default(), Mode::default(), CELLS);
        let mut render = Render::sized(&gpu, width, height, CELLS);
        let mut camera = Camera::new(width as f32 / height as f32);
        render.lend(&lent.view);

        let drive = Drive {
            low: 0.8,
            mid: 0.4,
            high: 0.3,
            level: 0.6,
            open: 1.0,
            ..Drive::default()
        };
        for _ in 0..3 {
            camera.update(&drive, 1.0 / 60.0);
            sim.step(&mut fields, &drive, 1.0 / 60.0);
            render.follow(&sim);
        }
        render.hold(true);

        for size in [(width, height), (100, 60)] {
            if size != render.size() {
                render.resize(size.0, size.1);
                camera.set_aspect(size.0 as f32 / size.1 as f32);
            }

            // On WARP the first frame drawn after `hold` was a level off the next in some channels,
            // on either path, so the comparison starts a frame later.
            render.draw(&fields, &drive, &camera);
            let buffer = render.draw(&fields, &drive, &camera);
            let slots = read_slot(&gpu, buffer, size);

            let acquire = lent.acquire(&gpu).expect("acquire");
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            render.record_lent(&mut encoder, &fields, &drive, &camera);
            let release = lent.release(&gpu).expect("release");
            let index = gpu.queue.submit([acquire, encoder.finish(), release]);
            gpu.device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: None,
                })
                .expect("the frame");

            let shown = corner(&host.read(), width, size);
            assert_ne!(
                shown,
                MAGENTA.repeat((size.0 * size.1) as usize),
                "{size:?}: Ember didn't write the texture"
            );
            assert!(
                slots
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[..3] != slots[..3]),
                "{size:?}: the frame is one flat colour"
            );
            let differ = shown
                .as_chunks::<4>()
                .0
                .iter()
                .zip(slots.as_chunks::<4>().0)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differ, 0, "{size:?}: {differ} pixels differ from the slots");
        }
    }
}
