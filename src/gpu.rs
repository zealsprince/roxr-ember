use wgpu::util::DeviceExt;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// How strong the graphics are, as far as the driver says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A card of its own.
    Discrete,
    AppleSilicon,
    /// Graphics built into the processor, a software driver or anything the driver won't name.
    Other,
}

impl Gpu {
    pub fn new() -> Result<(Gpu, String), String> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
            &instance, None,
        ))
        .map_err(|e| format!("no GPU adapter: {e}"))?;

        Gpu::from_adapter(&adapter)
    }

    pub fn from_adapter(adapter: &wgpu::Adapter) -> Result<(Gpu, String), String> {
        // R16Float storage is outside WebGPU's core set. Vulkan, Metal and DX12 adapters have it.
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

    /// What Auto goes by. Every Apple silicon Mac reports as integrated, a Max chip included, and
    /// they outrun the integrated graphics Low is there for.
    pub fn class(&self) -> Class {
        match self.device.adapter_info().device_type {
            wgpu::DeviceType::DiscreteGpu => Class::Discrete,

            wgpu::DeviceType::IntegratedGpu
                if cfg!(all(target_os = "macos", target_arch = "aarch64")) =>
            {
                Class::AppleSilicon
            }

            _ => Class::Other,
        }
    }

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

    pub fn uniform<T: bytemuck::Pod>(&self, label: &str, value: &T) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(value),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
    }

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
