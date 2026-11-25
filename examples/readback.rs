//! Times reading a GPU-written frame back to the CPU through a `MAP_READ`
//! buffer: a compute pass fills an rgba8 image, the image is copied into the
//! buffer, and the mapped rows are copied out. Run it with
//! `cargo run --release --example readback`. A cached memory type reads a
//! 1080p frame in about a millisecond, an uncached one in tens to hundreds.

use std::time::{Duration, Instant};

const FILL: &str = r#"
@group(0) @binding(0) var image: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> frame: vec4<u32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(image);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let v = f32((id.x + id.y + frame.x) % 256u) / 255.0;
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(v, 0.5, 1.0 - v, 1.0));
}
"#;

fn main() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("no GPU adapter");
    let info = adapter.get_info();
    println!("{} ({:?}, {})", info.name, info.backend, info.driver_info);

    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("no device");

    for (width, height) in [(1280u32, 720u32), (1920, 1080), (1000, 600)] {
        let (gpu, copy) = measure(&device, &queue, width, height);
        println!(
            "{width}x{height}: submit to mapped {:.3} ms, copy into a packed frame {:.3} ms",
            ms(gpu),
            ms(copy)
        );
    }
}

fn measure(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
) -> (Duration, Duration) {
    let image = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("image"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = image.create_view(&Default::default());

    let row = width * 4;
    let padded = row.div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded * height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fill"),
        source: wgpu::ShaderSource::Wgsl(FILL.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("fill"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fill"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniform.as_entire_binding(),
            },
        ],
    });

    let mut frame = vec![0u8; (row * height) as usize];
    let (mut gpu, mut copy) = (Duration::ZERO, Duration::ZERO);
    let (runs, warm) = (60u32, 10u32);

    for n in 0..runs {
        queue.write_buffer(&uniform, 0, bytemuck::cast_slice(&[n, 0u32, 0, 0]));

        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            image.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let start = Instant::now();
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.expect("map"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let mapped = Instant::now();

        {
            let data = slice.get_mapped_range().expect("mapped");
            for (out, src) in frame
                .chunks_exact_mut(row as usize)
                .zip(data.chunks_exact(padded as usize))
            {
                out.copy_from_slice(&src[..row as usize]);
            }
        }
        let copied = Instant::now();
        buffer.unmap();

        // The pattern's red at (0, 0) is the frame number, so a stale read
        // shows up here.
        assert_eq!(frame[0], (n % 256) as u8);

        if n >= warm {
            gpu += mapped - start;
            copy += copied - mapped;
        }
    }

    let counted = runs - warm;
    (gpu / counted, copy / counted)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}
