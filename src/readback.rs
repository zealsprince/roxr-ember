//! The readback buffer must stay host-cached: on an RX 6800 XT with resizable BAR, uncached memory
//! read a 1080p frame in 82 to 328 ms, this buffer in 1.4 to 2.7 ms.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::frames::Writer;
use crate::gpu::Gpu;

/// Storage images can't be sRGB, so the last pass applies the curve itself.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub fn padded_row(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

pub struct Output {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub buffer: wgpu::Buffer,
    pub width: u32,
    pub height: u32,
}

impl Output {
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Output {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded_row(width) * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Output {
            texture,
            view,
            buffer,
            width,
            height,
        }
    }

    pub fn copy(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row(self.width)),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    pub gpu: Duration,
    pub copy: Duration,
}

pub fn publish(
    gpu: &Gpu,
    buffer: &wgpu::Buffer,
    (width, height): (u32, u32),
    writer: &mut Writer,
    n: u64,
) -> Result<(u32, Cost), String> {
    let start = Instant::now();

    let (done, mapped) = mpsc::channel();
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = done.send(result);
    });
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("GPU wait: {e}"))?;
    mapped
        .recv()
        .map_err(|_| "the readback map never answered".to_string())?
        .map_err(|e| format!("readback map: {e}"))?;
    let waited = Instant::now();

    let slot = {
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("readback range: {e}"))?;
        let row = width as usize * 4;
        let padded = padded_row(width) as usize;

        writer.frame_at(n, width, height, |pixels| {
            if row == padded {
                pixels.copy_from_slice(&data[..pixels.len()]);
            } else {
                for (out, src) in pixels.chunks_exact_mut(row).zip(data.chunks_exact(padded)) {
                    out.copy_from_slice(&src[..row]);
                }
            }
        })
    };
    let copied = Instant::now();
    buffer.unmap();

    Ok((
        slot,
        Cost {
            gpu: waited - start,
            copy: copied - waited,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_pad_to_256_bytes() {
        assert_eq!(padded_row(1280), 5_120);
        assert_eq!(padded_row(1920), 7_680);
        assert_eq!(padded_row(1000), 4_096);
        assert_eq!(padded_row(16), 256);
    }
}
