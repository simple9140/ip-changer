//! 중복 실행 방지
//!
//! 프로필은 exe 옆에 저장되므로 exe 경로마다 하나씩만 실행한다(다른 폴더의 복사본은 따로 실행 가능).

use winsafe::{self as w, co};

const ERROR_ALREADY_EXISTS: u32 = 183;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *const core::ffi::c_void, owner: i32, name: *const u16) -> *mut core::ffi::c_void;
}

/// 프로그램이 끝날 때까지 들고 있어야 하는 표시. 핸들은 프로세스가 끝날 때 Windows가 닫는다.
pub struct Guard(());

/// 이 exe 경로를 나타내는 이름(창 클래스와 뮤텍스에 사용)
pub fn instance_id() -> String {
    let path = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    // FNV-1a
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("ip-changer-{hash:016x}")
}

/// 처음 실행이면 Some, 이미 실행 중이면 None
pub fn acquire(id: &str) -> Option<Guard> {
    let name: Vec<u16> = format!("Global\\{id}").encode_utf16().chain([0]).collect();
    let h = unsafe { CreateMutexW(core::ptr::null(), 0, name.as_ptr()) };
    let err = w::GetLastError();
    // 만들지 못한 경우: 다른 권한으로 이미 실행 중(액세스 거부)이면 막고, 그 밖의 오류는 실행을 막지 않는다
    let running = if h.is_null() { err == co::ERROR::ACCESS_DENIED } else { err.raw() == ERROR_ALREADY_EXISTS };
    (!running).then_some(Guard(()))
}

/// 먼저 실행된 창(편집 창이 열려 있으면 그 창)을 앞으로 가져온다. 찾지 못하면 false.
pub fn show_existing(id: &str) -> bool {
    // 먼저 실행된 쪽이 아직 창을 만드는 중일 수 있어 잠시 기다린다
    for _ in 0..20 {
        if let Ok(Some(wnd)) = w::HWND::FindWindow(Some(w::AtomStr::from_str(id)), None) {
            if wnd.IsIconic() {
                wnd.ShowWindow(co::SW::RESTORE);
            }
            wnd.GetLastActivePopup().unwrap_or(wnd).SetForegroundWindow();
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}
