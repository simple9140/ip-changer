//! 모니터별 배율(Per-Monitor V2) 처리 도우미
//!
//! winsafe는 시작 시점의 시스템 DPI만 사용하므로, 창이 놓인 모니터의 DPI로
//! 좌표·글꼴을 직접 다시 계산한다.

use std::cell::RefCell;
use winsafe::{self as w, co, guard::DeleteObjectGuard, msg, prelude::*};

/// 96 DPI(100%) 기준 값을 주어진 DPI로 변환
pub fn sc(v: i32, dpi: u32) -> i32 {
    w::MulDiv(v, dpi as i32, 96)
}

/// 시스템 DPI(주 모니터, 프로세스 시작 시점)
pub fn system_dpi() -> u32 {
    w::HWND::NULL
        .GetDC()
        .map(|hdc| hdc.GetDeviceCaps(co::GDC::LOGPIXELSY) as u32)
        .unwrap_or(96)
}

pub fn window_dpi(hwnd: &w::HWND) -> u32 {
    match hwnd.GetDpiForWindow() {
        0 => system_dpi(),
        d => d,
    }
}

/// 창 하나의 DPI별 글꼴을 보관
#[derive(Default)]
pub struct FontCache {
    font: RefCell<Option<DeleteObjectGuard<w::HFONT>>>,
}

impl FontCache {
    /// 주어진 DPI용 Windows 기본 UI 글꼴(메시지 글꼴)을 만들어 모든 자식 컨트롤에 적용
    pub fn apply(&self, parent: &w::HWND, dpi: u32) {
        let mut ncm = w::NONCLIENTMETRICS::default();
        let ok = unsafe {
            w::SystemParametersInfo(
                co::SPI::GETNONCLIENTMETRICS,
                std::mem::size_of::<w::NONCLIENTMETRICS>() as _,
                &mut ncm,
                co::SPIF::NoValue,
            )
        };
        if ok.is_err() {
            return;
        }
        let mut lf = ncm.lfMessageFont;
        // 시스템 DPI 기준 높이를 창 DPI로 환산
        lf.lfHeight = w::MulDiv(lf.lfHeight, dpi as i32, system_dpi() as i32);
        let Ok(font) = w::HFONT::CreateFontIndirect(&lf) else { return };
        let hfont = unsafe { font.raw_copy() };
        parent.EnumChildWindows(|h| {
            unsafe {
                h.SendMessage(msg::WmSetFont { hfont: hfont.raw_copy(), redraw: true });
            }
            true
        });
        // 이전 글꼴은 자식들이 새 글꼴로 바뀐 뒤 해제
        *self.font.borrow_mut() = Some(font);
    }
}

/// 자식 컨트롤을 96 DPI 기준 좌표로 배치
pub fn place(ctrl: &w::HWND, dpi: u32, x: i32, y: i32, cx: i32, cy: i32) {
    let _ = ctrl.MoveWindow(
        w::POINT::with(sc(x, dpi), sc(y, dpi)),
        w::SIZE::with(sc(cx, dpi).max(1), sc(cy, dpi).max(1)),
        true,
    );
}

/// 이미 픽셀 단위로 계산된 좌표로 배치
pub fn place_px(ctrl: &w::HWND, x: i32, y: i32, cx: i32, cy: i32) {
    let _ = ctrl.MoveWindow(w::POINT::with(x, y), w::SIZE::with(cx.max(1), cy.max(1)), true);
}

/// 창이 만들어진 모니터의 DPI가 시스템 DPI와 다르면, 원하는 클라이언트 크기(96 DPI 기준)로 창 크기를 맞춘다.
pub fn fit_client_size(hwnd: &w::HWND, dpi: u32, cx: i32, cy: i32) {
    let (Ok(rc_wnd), Ok(rc_cli)) = (hwnd.GetWindowRect(), hwnd.GetClientRect()) else { return };
    let nc_w = (rc_wnd.right - rc_wnd.left) - (rc_cli.right - rc_cli.left);
    let nc_h = (rc_wnd.bottom - rc_wnd.top) - (rc_cli.bottom - rc_cli.top);
    let _ = hwnd.SetWindowPos(
        w::HwndPlace::None,
        w::POINT::default(),
        w::SIZE::with(sc(cx, dpi) + nc_w, sc(cy, dpi) + nc_h),
        co::SWP::NOMOVE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
}

/// 프로그램을 실행한 모니터(탐색기가 넘겨준 모니터, 없으면 마우스 커서가 있는 모니터)
fn launch_monitor() -> w::HMONITOR {
    const STARTF_USEMONITOR: u32 = 0x400;
    let si = w::GetStartupInfo();
    if si.dwFlags.raw() & STARTF_USEMONITOR != 0 {
        // 이 경우 hStdOutput에 HMONITOR가 들어 있다
        return unsafe { w::HMONITOR::from_ptr(si.hStdOutput.ptr()) };
    }
    w::HMONITOR::MonitorFromPoint(w::GetCursorPos().unwrap_or_default(), co::MONITOR::DEFAULTTONEAREST)
}

/// 실행한 모니터의 작업 영역 가운데로 창을 옮기고, 그 모니터 배율에 맞는 크기로 맞춘다.
/// 돌려주는 값은 최종 창 DPI.
pub fn place_on_launch_monitor(hwnd: &w::HWND, cx: i32, cy: i32) -> u32 {
    place_in_monitor(hwnd, &launch_monitor(), None, cx, cy)
}

/// 팝업 창을 부모 창이 있는 모니터 배율로 크기를 맞춘 뒤 부모 창 가운데에 놓는다(화면 밖으로 나가지 않게).
pub fn center_on_owner(hwnd: &w::HWND, owner: &w::HWND, cx: i32, cy: i32) -> u32 {
    let hmon = owner.MonitorFromWindow(co::MONITOR::DEFAULTTONEAREST);
    place_in_monitor(hwnd, &hmon, owner.GetWindowRect().ok(), cx, cy)
}

/// `hmon` 모니터로 창을 옮겨 그 배율의 크기(96 DPI 기준 cx×cy)로 맞추고,
/// `anchor` 사각형(없으면 작업 영역) 가운데에 놓되 작업 영역 안으로 제한한다.
fn place_in_monitor(hwnd: &w::HWND, hmon: &w::HMONITOR, anchor: Option<w::RECT>, cx: i32, cy: i32) -> u32 {
    let Ok(mi) = hmon.GetMonitorInfo() else { return window_dpi(hwnd) };
    let wa = mi.rcWork;
    let center = anchor.unwrap_or(wa);
    // 먼저 대상 모니터 안으로 옮겨서 창 DPI가 그 모니터 값이 되게 함
    let _ = hwnd.SetWindowPos(
        w::HwndPlace::None,
        w::POINT::with(wa.left + 20, wa.top + 20),
        w::SIZE::default(),
        co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
    let dpi = window_dpi(hwnd);
    fit_client_size(hwnd, dpi, cx, cy);
    if let Ok(rc) = hwnd.GetWindowRect() {
        // 화면이 작으면 작업 영역 높이에 맞춘다(내용은 각 창의 layout이 줄여서 배치)
        if rc.bottom - rc.top > wa.bottom - wa.top {
            let _ = hwnd.SetWindowPos(
                w::HwndPlace::None,
                w::POINT::default(),
                w::SIZE::with(rc.right - rc.left, wa.bottom - wa.top),
                co::SWP::NOMOVE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
            );
        }
    }
    if let Ok(rc) = hwnd.GetWindowRect() {
        let (w_, h_) = (rc.right - rc.left, rc.bottom - rc.top);
        let x = center.left + ((center.right - center.left) - w_) / 2;
        let y = center.top + ((center.bottom - center.top) - h_) / 2;
        // 작업 영역 밖으로 나가지 않게(창이 더 크면 왼쪽/위 맞춤)
        let x = x.min(wa.right - w_).max(wa.left);
        let y = y.min(wa.bottom - h_).max(wa.top);
        let _ = hwnd.SetWindowPos(
            w::HwndPlace::None,
            w::POINT::with(x, y),
            w::SIZE::default(),
            co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE,
        );
    }
    window_dpi(hwnd)
}

/// WM_DPICHANGED: Windows가 제안한 사각형을 그대로 적용
pub fn apply_suggested_rect(hwnd: &w::HWND, p: &msg::Wm) {
    let rc = unsafe { &*(p.lparam as *const w::RECT) };
    let _ = hwnd.SetWindowPos(
        w::HwndPlace::None,
        w::POINT::with(rc.left, rc.top),
        w::SIZE::with(rc.right - rc.left, rc.bottom - rc.top),
        co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
}

/// 새 DPI(WM_DPICHANGED의 wParam 하위 16비트)
pub fn dpi_from_wparam(p: &msg::Wm) -> u32 {
    (p.wparam & 0xffff) as u32
}
