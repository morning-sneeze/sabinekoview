//! ウィンドウの位置の復元（シート No.130・No.132・No.133）。
//!
//! 閉じたときのウィンドウの左上（外枠）を論理ピクセルで保存し、次の起動でそこに置く。
//! モニター構成が変わって画面の外になる場合は、画面の中に収める。
//! Windows では、OS からモニターの作業領域（タスクバーを除いた広さ）を取って補正する。

use egui::{Pos2, Rect, Vec2, pos2};

/// 保存してあった位置と大きさ（論理ピクセル）と、そのときの拡大率。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Saved {
    /// 外枠の左上。
    pub pos: Pos2,
    /// 外枠の大きさ。
    pub outer: Vec2,
    /// 保存したときの拡大率（論理ピクセル1つあたりの画素数）。
    pub scale: f32,
}

#[cfg(any(windows, target_os = "linux", test))]
/// `rect` が `area` の中に収まるよう動かした左上。大きすぎるときは左上をそろえる。
pub fn fit_into(rect: Rect, area: Rect) -> Pos2 {
    let max = area.max - rect.size();
    pos2(
        rect.min.x.min(max.x).max(area.min.x),
        rect.min.y.min(max.y).max(area.min.y),
    )
}

/// 起動するときに置く位置（論理ピクセル）。None なら OS（と eframe）に任せて中央に置く。
pub fn restore(saved: Option<Saved>) -> Option<Pos2> {
    let saved = saved?;
    platform::correct(saved)
}

#[cfg(windows)]
mod platform {
    use super::{Saved, fit_into};
    use egui::{Pos2, Rect, pos2, vec2};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    /// 保存した位置に一番近いモニターの作業領域に収める。
    pub fn correct(saved: Saved) -> Option<Pos2> {
        let s = saved.scale.max(0.5);
        let min = saved.pos * s;
        let size = saved.outer * s;
        let rect = RECT {
            left: min.x.round() as i32,
            top: min.y.round() as i32,
            right: (min.x + size.x).round() as i32,
            bottom: (min.y + size.y).round() as i32,
        };
        // SAFETY: 渡すのはこの関数の中の値だけで、OS は読み書きするだけ。
        unsafe {
            let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
            if monitor.is_invalid() {
                return Some(saved.pos);
            }
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Some(saved.pos);
            }
            let (mut dx, mut dy) = (96u32, 96u32);
            let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
                dx as f32 / 96.0
            } else {
                s
            };
            let w = info.rcWork;
            let work = Rect::from_min_max(
                pos2(w.left as f32, w.top as f32),
                pos2(w.right as f32, w.bottom as f32),
            );
            // 大きさはそのモニターの拡大率で数え直す。
            let size = saved.outer * scale;
            let p = fit_into(Rect::from_min_size(min, vec2(size.x, size.y)), work);
            Some(pos2(p.x / scale, p.y / scale))
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Saved, fit_into, pick_area};
    use egui::{Pos2, Rect, pos2, vec2};
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    /// X11：X サーバーからモニターの配置と作業領域（_NET_WORKAREA）を取って補正する。
    /// Wayland ではアプリがウィンドウの位置を決められないので、何もしない。
    pub fn correct(saved: Saved) -> Option<Pos2> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return Some(saved.pos);
        }
        let monitors = x11_monitors().unwrap_or_default();
        if monitors.is_empty() {
            return Some(saved.pos);
        }
        let s = saved.scale.max(0.5);
        let rect = Rect::from_min_size(saved.pos * s, saved.outer * s);
        let area = pick_area(rect, &monitors);
        let p = fit_into(rect, area);
        Some(pos2(p.x / s, p.y / s))
    }

    /// モニターの範囲（作業領域と重なる部分）。先頭が主モニター。
    fn x11_monitors() -> Option<Vec<Rect>> {
        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen_num)?.root;
        let reply = conn.randr_get_monitors(root, true).ok()?.reply().ok()?;
        let mut monitors: Vec<(bool, Rect)> = reply
            .monitors
            .iter()
            .map(|m| {
                let r = Rect::from_min_size(
                    pos2(m.x as f32, m.y as f32),
                    vec2(m.width as f32, m.height as f32),
                );
                (m.primary, r)
            })
            .collect();
        monitors.sort_by_key(|(primary, _)| !primary);
        // デスクトップ環境が知らせる作業領域（パネルを除いた広さ）。あれば各モニターと重ねる。
        let work = conn
            .intern_atom(true, b"_NET_WORKAREA")
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|a| {
                conn.get_property(false, root, a.atom, AtomEnum::CARDINAL, 0, 4)
                    .ok()?
                    .reply()
                    .ok()
            })
            .and_then(|p| {
                let v: Vec<u32> = p.value32()?.collect();
                (v.len() >= 4).then(|| {
                    Rect::from_min_size(
                        pos2(v[0] as f32, v[1] as f32),
                        vec2(v[2] as f32, v[3] as f32),
                    )
                })
            });
        Some(
            monitors
                .into_iter()
                .map(|(_, m)| match work {
                    Some(w) if m.intersects(w) => m.intersect(w),
                    _ => m,
                })
                .collect(),
        )
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Saved;
    use egui::Pos2;

    pub fn correct(saved: Saved) -> Option<Pos2> {
        Some(saved.pos)
    }
}

/// ウィンドウを置くモニター：一番重なっているもの。どれとも重ならなければ先頭（主モニター）。
#[cfg(any(target_os = "linux", test))]
fn pick_area(rect: Rect, monitors: &[Rect]) -> Rect {
    monitors
        .iter()
        .map(|m| (m, m.intersect(rect)))
        .filter(|(_, i)| i.is_positive())
        .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .map(|(m, _)| *m)
        .unwrap_or(monitors[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn fit_into_moves_inside() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
        let r = Rect::from_min_size(pos2(1800.0, 900.0), vec2(800.0, 600.0));
        assert_eq!(fit_into(r, area), pos2(1120.0, 440.0));
        let r = Rect::from_min_size(pos2(-500.0, -20.0), vec2(800.0, 600.0));
        assert_eq!(fit_into(r, area), pos2(0.0, 0.0));
        // 作業領域より大きいときは左上をそろえる。
        let r = Rect::from_min_size(pos2(100.0, 100.0), vec2(3000.0, 2000.0));
        assert_eq!(fit_into(r, area), pos2(0.0, 0.0));
        // 中にあれば動かさない。
        let r = Rect::from_min_size(pos2(100.0, 100.0), vec2(800.0, 600.0));
        assert_eq!(fit_into(r, area), pos2(100.0, 100.0));
    }

    #[test]
    fn picks_monitor_with_most_overlap() {
        let left = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
        let right = Rect::from_min_size(pos2(1920.0, 0.0), vec2(2560.0, 1440.0));
        let mons = [left, right];
        let on_right = Rect::from_min_size(pos2(1800.0, 100.0), vec2(800.0, 600.0));
        assert_eq!(pick_area(on_right, &mons), right);
        // どれとも重ならない（外したモニターの上にあった）ときは主モニター。
        let gone = Rect::from_min_size(pos2(5000.0, 100.0), vec2(800.0, 600.0));
        assert_eq!(pick_area(gone, &mons), left);
        assert_eq!(fit_into(gone, left), pos2(1120.0, 100.0));
    }
}
