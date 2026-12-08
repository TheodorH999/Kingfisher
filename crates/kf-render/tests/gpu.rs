//! The other tests that need a GPU pass without doing anything if there is none. Where there has to be one
//! (`KF_REQUIRE_GPU` is set, as in CI), this one fails instead.
use eframe::wgpu;

#[test]
fn there_is_a_gpu_where_one_is_required() {
    if std::env::var_os("KF_REQUIRE_GPU").is_none() {
        return;
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("a GPU adapter");
    println!("GPU: {:?}", adapter.get_info());
    pollster::block_on(adapter.request_device(&Default::default())).expect("a GPU device");
}
