//! 알림/확인 팝업
//!
//! MessageBox는 소유 창이 아니라 모니터 가운데에 뜨므로, 소유 창 가운데에 뜨는
//! TaskDialog(POSITION_RELATIVE_TO_WINDOW)를 쓴다. 실패하면 MessageBox로 대체.

use winsafe::{self as w, co};

pub enum Kind {
    Error,
    Warning,
}

fn icon(kind: &Kind) -> (co::TD_ICON, co::MB) {
    match kind {
        Kind::Error => (co::TD_ICON::ERROR, co::MB::ICONERROR),
        Kind::Warning => (co::TD_ICON::WARNING, co::MB::ICONWARNING),
    }
}

/// 확인 버튼만 있는 알림
pub fn alert(owner: &w::HWND, title: &str, text: &str, kind: Kind) {
    let (td, mb) = icon(&kind);
    let r = w::TaskDialogIndirect(&w::TASKDIALOGCONFIG {
        hwnd_parent: Some(owner),
        flags: co::TDF::POSITION_RELATIVE_TO_WINDOW | co::TDF::ALLOW_DIALOG_CANCELLATION,
        common_buttons: co::TDCBF::OK,
        window_title: Some(title),
        main_icon: w::IconIdTd::Td(td),
        content: Some(text),
        ..Default::default()
    });
    if r.is_err() {
        let _ = owner.MessageBox(text, title, co::MB::OK | mb);
    }
}

/// 예/아니요 확인. "예"면 true.
pub fn confirm(owner: &w::HWND, title: &str, text: &str) -> bool {
    let r = w::TaskDialogIndirect(&w::TASKDIALOGCONFIG {
        hwnd_parent: Some(owner),
        flags: co::TDF::POSITION_RELATIVE_TO_WINDOW | co::TDF::ALLOW_DIALOG_CANCELLATION,
        common_buttons: co::TDCBF::YES | co::TDCBF::NO,
        default_button_id: co::DLGID::NO.raw(),
        window_title: Some(title),
        main_icon: w::IconIdTd::Td(co::TD_ICON::WARNING),
        content: Some(text),
        ..Default::default()
    });
    match r {
        Ok((id, _, _)) => id == co::DLGID::YES,
        Err(_) => owner
            .MessageBox(text, title, co::MB::YESNO | co::MB::ICONQUESTION)
            .map(|id| id == co::DLGID::YES)
            .unwrap_or(false),
    }
}
