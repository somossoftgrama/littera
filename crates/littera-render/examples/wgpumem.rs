//! Split RSS between the wgpu/llvmpipe floor and the renderer.
fn rss() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("VmRSS"))
        .unwrap_or("VmRSS ?")
        .trim()
        .to_string()
}
fn main() {
    println!("before      : {}", rss());
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(desc);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    println!("adapter     : {} | {}", adapter.get_info().name, rss());
    for (label, hints) in [
        ("default", wgpu::MemoryHints::default()),
        ("memory_usage", wgpu::MemoryHints::MemoryUsage),
    ] {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("mem"),
            memory_hints: hints,
            ..Default::default()
        }))
        .unwrap();
        println!("device {:<12}: {}", label, rss());
        drop(queue);
        drop(device);
        println!("dropped {:<11}: {}", label, rss());
    }
}
