//! wgpu bootstrapping shared by the windowed app and the screenshot mode.

#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub adapter_name: String,
    pub backend: wgpu::Backend,
}

pub fn headless_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Same as headless: the display handle is only needed by the GL backend on
/// Wayland/X11, and Vulkan/DX12/Metal do not look at it.
pub fn windowed_instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

pub fn request_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
) -> Result<wgpu::Adapter, String> {
    let opts = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: surface,
        ..Default::default()
    };
    pollster::block_on(instance.request_adapter(&opts)).map_err(|e| format!("no GPU adapter: {e}"))
}

pub fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), String> {
    let desc = wgpu::DeviceDescriptor {
        label: Some("littera"),
        ..Default::default()
    };
    pollster::block_on(adapter.request_device(&desc)).map_err(|e| format!("no GPU device: {e}"))
}

pub fn describe(adapter: &wgpu::Adapter) -> GpuInfo {
    let info = adapter.get_info();
    GpuInfo {
        adapter_name: info.name.clone(),
        backend: info.backend,
    }
}
