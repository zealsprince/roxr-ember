//! The GPU: one device and queue. The renderer runs it headless, with no
//! surface. Each part of the scene keeps a clone (wgpu's handles are shared
//! references) and submits its own work. The readback is the one place that
//! waits on the GPU.

use wgpu::util::DeviceExt;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The default adapter, or the one `WGPU_BACKEND` and
    /// `WGPU_ADAPTER_NAME` pick. Returns its name for the log.
    pub fn new() -> Result<(Gpu, String), String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
            &instance, None,
        ))
        .map_err(|e| format!("no GPU adapter: {e}"))?;

        Gpu::from_adapter(&adapter)
    }

    /// A device on `adapter`, which has to bind R16Float for storage.
    /// Returns its name for the log. The preview picks its adapter for its
    /// window's surface and comes in here.
    pub fn from_adapter(adapter: &wgpu::Adapter) -> Result<(Gpu, String), String> {
        // The solver's scratch fields are R16Float, which WebGPU's core set
        // can't bind for storage. Vulkan, Metal and DX12 adapters can.
        let features = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        if !adapter.features().contains(features) {
            return Err("the adapter can't bind R16Float for storage".into());
        }
        let r16 = adapter.get_texture_format_features(wgpu::TextureFormat::R16Float);
        if !r16
            .allowed_usages
            .contains(wgpu::TextureUsages::STORAGE_BINDING)
        {
            return Err("the adapter can't bind R16Float for storage".into());
        }

        // Timestamps time the sim and the draw for the log, when there are any.
        let timed = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("ember"),
            required_features: features | timed,
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;

        let info = adapter.get_info();
        let name = format!("{} on {:?} ({})", info.name, info.backend, info.driver_info);
        Ok((Gpu { device, queue }, name))
    }

    /// A compute pipeline from WGSL source, with its bind group layouts
    /// derived from the shader.
    pub fn compute(&self, label: &str, source: &str, entry: &str) -> wgpu::ComputePipeline {
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });

        self.device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
    }

    /// A uniform buffer holding `value`, written again each step with
    /// `queue.write_buffer`.
    pub fn uniform<T: bytemuck::Pod>(&self, label: &str, value: &T) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(value),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
    }

    /// A bind group for group 0 of `pipeline`, binding each resource at its
    /// index.
    pub fn bind(
        &self,
        pipeline: &wgpu::ComputePipeline,
        resources: &[wgpu::BindingResource],
    ) -> wgpu::BindGroup {
        let entries: Vec<wgpu::BindGroupEntry> = resources
            .iter()
            .enumerate()
            .map(|(i, resource)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: resource.clone(),
            })
            .collect();

        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }
}
