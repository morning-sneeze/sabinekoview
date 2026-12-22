//! GPU の準備（wgpu の設定）。起動を速くするための工夫をまとめる。

use std::sync::Arc;

use eframe::egui_wgpu::WgpuSetupCreateNew;
use eframe::wgpu::{Adapter, DeviceType, MemoryHints, Surface};

/// 描画方式を環境変数で指定されていないか。Windows では DirectX 12 だけを使う。
/// 動かない環境のために、環境変数 WGPU_BACKEND で変えられるようにしておく。
#[cfg(windows)]
pub fn uses_default_backend() -> bool {
    std::env::var_os("WGPU_BACKEND").is_none()
}

pub fn configure(setup: &mut WgpuSetupCreateNew) {
    // 既定では Vulkan と OpenGL も調べるので、その分起動が遅れる。
    #[cfg(windows)]
    if uses_default_backend() {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }
    // 任せると、GPU を全部調べたあと、選ぶためにもう一度全部調べ直す。
    // 調べ終えた一覧から選べば1回で済む（環境変数で好みを指定されたときは任せる）。
    if std::env::var_os("WGPU_POWER_PREF").is_none() {
        setup.native_adapter_selector = Some(Arc::new(select));
    }
    // 既定では、画像を GPU に送るための 64MB 以上のメモリを、送り終えても持ち続ける。
    // 必要な分だけ取り、すぐに返すようにする。
    let describe = setup.device_descriptor.clone();
    setup.device_descriptor = Arc::new(move |adapter| {
        let mut desc = describe(adapter);
        desc.memory_hints = MemoryHints::MemoryUsage;
        desc
    });
}

/// ウィンドウに描ける GPU から、一番速そうなものを選ぶ（wgpu の HighPerformance と同じ順）。
fn select(adapters: &[Adapter], surface: Option<&Surface<'_>>) -> Result<Adapter, String> {
    adapters
        .iter()
        .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
        .min_by_key(|a| rank(a.get_info().device_type))
        .cloned()
        .ok_or_else(|| "no suitable GPU adapter found".into())
}

fn rank(device_type: DeviceType) -> u8 {
    match device_type {
        DeviceType::DiscreteGpu => 1,
        DeviceType::IntegratedGpu => 2,
        DeviceType::Other => 3,
        DeviceType::VirtualGpu => 4,
        DeviceType::Cpu => 5,
    }
}

/// ウィンドウを作るのと並行して、ドライバーの読み込みとデバイスの作成を先に済ませる。
/// Direct3D 12 のデバイスは GPU ごとに1つで、先に作っておくと、本番ではそれがすぐに返る。
/// 本番の準備が終わるまで、返り値を捨てずに持っておく。
#[cfg(windows)]
pub fn warm_up() -> impl Sized {
    use eframe::wgpu::{Backends, Instance, InstanceDescriptor};
    std::thread::Builder::new()
        .name("gpu-warm-up".into())
        .spawn(|| {
            let mut desc = InstanceDescriptor::new_without_display_handle();
            desc.backends = Backends::DX12;
            pollster::block_on(Instance::new(desc).enumerate_adapters(Backends::DX12))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_real_gpus() {
        let mut types = [
            DeviceType::Cpu,
            DeviceType::Other,
            DeviceType::IntegratedGpu,
            DeviceType::DiscreteGpu,
        ];
        types.sort_by_key(|t| rank(*t));
        assert_eq!(types[0], DeviceType::DiscreteGpu);
        assert_eq!(types[3], DeviceType::Cpu);
    }
}
