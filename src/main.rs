// 릴리스 빌드에서 콘솔 창 숨김
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod popup;
mod scale;
mod single;

use ip_changer::net::{self, AdapterInfo};
use ip_changer::profile::{self, Config, Profile};
use scale::{place, place_px, sc, FontCache};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use winsafe::{self as w, co, gui, prelude::*};

/// 버전과 제작자. 상태 표시줄 오른쪽 끝에 표시(앞의 탭 = 칸 가운데 정렬, 오른쪽 정렬은 크기 조절 손잡이에 가려짐)
const VERSION_TEXT: &str = concat!("\tv", env!("CARGO_PKG_VERSION"), " · fox");
/// 어댑터 상태 자동 확인 주기
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

const W: i32 = 760; // 시작 클라이언트 크기(96 DPI 기준)
const H: i32 = 560;
const MIN_W: i32 = 600;
const MIN_H: i32 = 420;
const M: i32 = 10;

const ADAPTER_COLS: [(&str, i32); 5] = [("이름", 170), ("상태", 60), ("IPv4", 150), ("게이트웨이", 120), ("DNS", 210)];
const PROFILE_COLS: [(&str, i32); 4] = [("이름", 140), ("인터페이스", 120), ("설정", 360), ("임시 라우트", 90)];

thread_local! {
    /// 작업 스레드가 끝났을 때 UI 스레드에서 메인 창을 찾기 위함
    static MAIN: RefCell<Option<MainWindow>> = const { RefCell::new(None) };
}

struct State {
    config: RefCell<Config>,
    adapters: RefCell<Vec<AdapterInfo>>,
    busy: Cell<bool>,
    /// 적용 중에 창을 닫으려 함: 적용이 끝나면 닫는다
    close_after_apply: Cell<bool>,
    /// 설정 파일을 읽지 못함: 처음 저장할 때 원본을 백업해야 함
    load_failed: Cell<bool>,
    fonts: FontCache,
}

#[derive(Clone)]
struct MainWindow {
    wnd: gui::WindowMain,
    lbl_adapters: gui::Label,
    btn_refresh: gui::Button,
    chk_all_adapters: gui::CheckBox,
    lv_adapters: gui::ListView,
    lbl_profiles: gui::Label,
    lv_profiles: gui::ListView,
    btn_apply: gui::Button,
    btn_add: gui::Button,
    btn_edit: gui::Button,
    btn_delete: gui::Button,
    status: gui::StatusBar,
    st: Rc<State>,
}

fn main() {
    // 같은 exe를 두 번 띄우면 서로의 profiles.toml을 덮어쓰므로 먼저 뜬 창을 보여 준다
    let id = single::instance_id();
    let Some(_guard) = single::acquire(&id) else {
        if !single::show_existing(&id) {
            let _ = w::HWND::NULL.MessageBox("IP 변경기가 이미 실행 중입니다.", "IP 변경기", co::MB::ICONINFORMATION);
        }
        return;
    };
    let app = MainWindow::new(&id);
    app.events();
    MAIN.with(|m| *m.borrow_mut() = Some(app.clone()));
    if let Err(e) = app.wnd.run_main(None) {
        let _ = w::HWND::NULL.MessageBox(&e.to_string(), "IP 변경기 오류", co::MB::ICONERROR);
    }
}

fn list_view(wnd: &gui::WindowMain, cols: &[(&str, i32)]) -> gui::ListView {
    let cols: Vec<(&str, i32)> = cols.iter().map(|(t, w)| (*t, gui::dpi_x(*w))).collect();
    gui::ListView::new(
        wnd,
        gui::ListViewOpts {
            size: (10, 10),
            control_style: co::LVS::REPORT | co::LVS::NOSORTHEADER | co::LVS::SHOWSELALWAYS | co::LVS::SINGLESEL,
            control_ex_style: co::LVS_EX::FULLROWSELECT | co::LVS_EX::GRIDLINES | co::LVS_EX::DOUBLEBUFFER,
            columns: &cols,
            ..Default::default()
        },
    )
}

fn button(wnd: &gui::WindowMain, text: &str) -> gui::Button {
    gui::Button::new(wnd, gui::ButtonOpts { text, width: 10, height: 10, ..Default::default() })
}

fn label(wnd: &gui::WindowMain, text: &str) -> gui::Label {
    gui::Label::new(wnd, gui::LabelOpts { text, size: (10, 10), ..Default::default() })
}

impl MainWindow {
    fn new(class_name: &str) -> Self {
        let wnd = gui::WindowMain::new(gui::WindowMainOpts {
            class_name,
            title: "IP 변경기",
            class_icon: gui::Icon::Id(1), // assets/app.rc의 1번 아이콘
            size: gui::dpi(W, H),
            style: co::WS::CAPTION
                | co::WS::SYSMENU
                | co::WS::CLIPCHILDREN
                | co::WS::BORDER
                | co::WS::VISIBLE
                | co::WS::SIZEBOX
                | co::WS::MINIMIZEBOX
                | co::WS::MAXIMIZEBOX,
            ..Default::default()
        });
        let (config, load_err) = match Config::load() {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        let app = Self {
            lbl_adapters: label(&wnd, "현재 어댑터 상태"),
            btn_refresh: button(&wnd, "새로고침"),
            chk_all_adapters: gui::CheckBox::new(
                &wnd,
                gui::CheckBoxOpts { text: "모든 어댑터 표시", size: (10, 10), ..Default::default() },
            ),
            lv_adapters: list_view(&wnd, &ADAPTER_COLS),
            lbl_profiles: label(&wnd, "프로필  (더블클릭: 적용)"),
            lv_profiles: list_view(&wnd, &PROFILE_COLS),
            btn_apply: button(&wnd, "적용"),
            btn_add: button(&wnd, "추가"),
            btn_edit: button(&wnd, "편집"),
            btn_delete: button(&wnd, "삭제"),
            status: gui::StatusBar::new(&wnd, &[gui::SbPart::Proportional(3), gui::SbPart::Proportional(1)]),
            wnd,
            st: Rc::new(State {
                config: RefCell::new(config),
                adapters: RefCell::new(Vec::new()),
                busy: Cell::new(false),
                close_after_apply: Cell::new(false),
                load_failed: Cell::new(load_err.is_some()),
                fonts: FontCache::default(),
            }),
        };
        if let Some(e) = load_err {
            let e = format!("{e}\n\n원본 파일은 그대로 있습니다. 새로 저장하면 원본은 .bak 파일로 보관합니다.");
            // 창이 뜬 뒤 알림
            let app2 = app.clone();
            app.wnd.on().wm_activate_app(move |p| {
                if p.is_being_activated {
                    if let Some(e) = app2.take_pending(&e) {
                        app2.error_box("설정 파일 오류", &e);
                    }
                }
                Ok(())
            });
        }
        app
    }

    /// 설정 로드 오류를 한 번만 표시하기 위한 도우미
    fn take_pending(&self, e: &str) -> Option<String> {
        thread_local!(static SHOWN: Cell<bool> = const { Cell::new(false) });
        SHOWN.with(|s| if s.replace(true) { None } else { Some(e.to_string()) })
    }

    fn dpi(&self) -> u32 {
        scale::window_dpi(self.wnd.hwnd())
    }

    fn layout(&self) {
        let dpi = self.dpi();
        let Ok(rc) = self.wnd.hwnd().GetClientRect() else { return };
        let cw = rc.right;
        let sb_h = self.status.hwnd().GetWindowRect().map(|r| r.bottom - r.top).unwrap_or(0);
        let ch = rc.bottom - sb_h;
        let m = sc(M, dpi);

        // 위: 어댑터
        place(self.lbl_adapters.hwnd(), dpi, M, M + 6, 300, 20);
        place_px(self.btn_refresh.hwnd(), cw - m - sc(100, dpi), m, sc(100, dpi), sc(28, dpi));
        place_px(self.chk_all_adapters.hwnd(), cw - m - sc(100 + 12 + 150, dpi), m + sc(4, dpi), sc(150, dpi), sc(22, dpi));
        let lv_a_y = m + sc(34, dpi);
        let lv_a_h = sc(150, dpi);
        place_px(self.lv_adapters.hwnd(), m, lv_a_y, cw - 2 * m, lv_a_h);

        // 가운데: 프로필
        let lbl_p_y = lv_a_y + lv_a_h + sc(12, dpi);
        place_px(self.lbl_profiles.hwnd(), m, lbl_p_y, sc(400, dpi), sc(20, dpi));
        let btn_h = sc(30, dpi);
        let btn_y = ch - m - btn_h;
        let lv_p_y = lbl_p_y + sc(24, dpi);
        place_px(self.lv_profiles.hwnd(), m, lv_p_y, cw - 2 * m, (btn_y - sc(8, dpi) - lv_p_y).max(sc(40, dpi)));

        // 아래: 버튼
        let mut x = m;
        for (b, w) in [(&self.btn_apply, 100), (&self.btn_add, 84), (&self.btn_edit, 84), (&self.btn_delete, 84)] {
            place_px(b.hwnd(), x, btn_y, sc(w, dpi), btn_h);
            x += sc(w + 8, dpi);
        }
    }

    fn apply_dpi(&self, dpi: u32) {
        self.st.fonts.apply(self.wnd.hwnd(), dpi);
        for (lv, cols) in [(&self.lv_adapters, &ADAPTER_COLS[..]), (&self.lv_profiles, &PROFILE_COLS[..])] {
            if let Ok(it) = lv.cols().iter() {
                for (c, (_, w)) in it.zip(cols) {
                    let _ = c.set_width(sc(*w, dpi));
                }
            }
        }
        // 상태 표시줄은 글꼴이 바뀌면 높이를 다시 계산하도록 WM_SIZE 전달
        unsafe {
            self.status.hwnd().SendMessage(w::msg::WmSize {
                request: co::SIZE_R::RESTORED,
                client_area: w::SIZE::default(),
            });
        }
        self.layout();
    }

    fn set_status(&self, text: &str) {
        if let Some(p) = self.status.parts().iter().next() {
            let _ = p.set_text(text);
        }
    }

    fn error_box(&self, title: &str, msg: &str) {
        popup::alert(self.wnd.hwnd(), title, msg, popup::Kind::Error);
    }

    fn refresh_adapters(&self) -> w::AnyResult<()> {
        let list = match net::list_adapters() {
            Ok(l) => l,
            Err(e) => {
                self.error_box("어댑터 조회 실패", &e);
                return Ok(());
            }
        };
        self.update_adapters(list)
    }

    /// 내용이 달라졌을 때만 목록을 다시 그림
    fn update_adapters(&self, list: Vec<AdapterInfo>) -> w::AnyResult<()> {
        if *self.st.adapters.borrow() == list {
            return Ok(());
        }
        *self.st.adapters.borrow_mut() = list;
        self.render_adapters()
    }

    /// 네트워크 상태가 바뀌면 자동으로 목록 갱신
    fn start_watch(&self) {
        let wnd = self.wnd.clone();
        std::thread::spawn(move || {
            net::watch(WATCH_INTERVAL, |list| {
                wnd.run_ui_thread(move || {
                    MAIN.with(|m| match m.borrow().as_ref() {
                        Some(app) => app.update_adapters(list),
                        None => Ok(()),
                    })
                });
            });
        });
    }

    /// 어댑터 목록 표시: 마지막 선택 → 연결됨 → (체크 시) 나머지
    fn render_adapters(&self) -> w::AnyResult<()> {
        let all = self.st.adapters.borrow();
        let last = self.st.config.borrow().last_interface.clone();
        let list = net::ordered(&all, &last, "", self.chk_all_adapters.is_checked());
        // 자동 갱신 때 선택이 풀리지 않게 이름으로 기억
        let selected = self.lv_adapters.items().iter_selected().next().map(|i| i.text(0));
        self.lv_adapters.set_redraw(false);
        self.lv_adapters.items().delete_all()?;
        for a in list {
            let item = self.lv_adapters.items().add(
                &[
                    a.name.as_str(),
                    if a.up { "연결됨" } else { "끊김" },
                    &a.ipv4.join(", "),
                    &a.gateways.join(", "),
                    &a.dns.join(", "),
                ],
                None,
                (),
            )?;
            if selected.as_deref() == Some(a.name.as_str()) {
                item.select(true)?;
            }
        }
        self.lv_adapters.set_redraw(true);
        Ok(())
    }

    /// 마지막으로 선택한 인터페이스 기억(저장·적용 시)
    fn remember_interface(&self, iface: &str) {
        let changed = {
            let mut cfg = self.st.config.borrow_mut();
            if cfg.last_interface != iface {
                cfg.last_interface = iface.to_string();
                true
            } else {
                false
            }
        };
        if changed {
            self.save();
            let _ = self.render_adapters();
        }
    }

    fn refresh_profiles(&self, select: Option<usize>) -> w::AnyResult<()> {
        self.lv_profiles.items().delete_all()?;
        for p in &self.st.config.borrow().profiles {
            let routes = if p.routes.is_empty() { String::new() } else { format!("{}개", p.routes.len()) };
            self.lv_profiles.items().add(&[p.name.as_str(), p.interface.as_str(), &p.summary(), &routes], None, ())?;
        }
        if let Some(i) = select {
            if let Some(item) = self.lv_profiles.items().iter().nth(i) {
                item.select(true)?.ensure_visible()?;
            }
        }
        self.update_buttons();
        Ok(())
    }

    fn selected_profile(&self) -> Option<usize> {
        self.lv_profiles.items().iter_selected().next().map(|i| i.index() as usize)
    }

    fn update_buttons(&self) {
        let sel = self.selected_profile().is_some();
        let busy = self.st.busy.get();
        self.btn_apply.hwnd().EnableWindow(sel && !busy);
        self.btn_edit.hwnd().EnableWindow(sel && !busy);
        self.btn_delete.hwnd().EnableWindow(sel && !busy);
        self.btn_add.hwnd().EnableWindow(!busy);
    }

    fn save(&self) {
        if self.st.load_failed.get() {
            // 읽지 못한 원본을 덮어쓰지 않도록 먼저 보관. 실패하면 저장하지 않음
            match profile::set_aside(&profile::config_path()) {
                Ok(backup) => {
                    self.st.load_failed.set(false);
                    if let Some(b) = backup {
                        let msg = format!("읽지 못한 기존 설정 파일을 보관했습니다.\n{}", b.display());
                        popup::alert(self.wnd.hwnd(), "설정 파일 보관", &msg, popup::Kind::Warning);
                    }
                }
                Err(e) => {
                    self.error_box("저장 실패", &e);
                    return;
                }
            }
        }
        let res = self.st.config.borrow().save();
        if let Err(e) = res {
            self.error_box("저장 실패", &e);
        }
    }

    fn open_editor(&self, index: Option<usize>) -> w::AnyResult<()> {
        if self.st.busy.get() {
            return Ok(());
        }
        let _ = self.refresh_adapters();
        let (title, profile) = match index {
            Some(i) => ("프로필 편집", self.st.config.borrow().profiles[i].clone()),
            None => {
                // 기본 인터페이스: 마지막 선택 → 첫 번째 연결된 인터페이스
                let last = self.st.config.borrow().last_interface.clone();
                let adapters = self.st.adapters.borrow();
                let iface = net::ordered(&adapters, &last, "", false)
                    .first()
                    .map(|a| a.name.clone())
                    .unwrap_or(last);
                ("새 프로필", Profile { interface: iface, mask: "255.255.255.0".into(), ..Default::default() })
            }
        };
        let adapters = self.st.adapters.borrow().clone();
        let last = self.st.config.borrow().last_interface.clone();
        if let Some(p) = editor::show(&self.wnd, title, profile, &adapters, &last) {
            let iface = p.interface.clone();
            let sel = {
                let mut cfg = self.st.config.borrow_mut();
                match index {
                    Some(i) => {
                        cfg.profiles[i] = p;
                        i
                    }
                    None => {
                        cfg.profiles.push(p);
                        cfg.profiles.len() - 1
                    }
                }
            };
            self.save();
            self.remember_interface(&iface);
            self.refresh_profiles(Some(sel))?;
        }
        Ok(())
    }

    fn delete_selected(&self) -> w::AnyResult<()> {
        let Some(i) = self.selected_profile() else { return Ok(()) };
        let name = self.st.config.borrow().profiles[i].name.clone();
        if popup::confirm(self.wnd.hwnd(), "삭제 확인", &format!("\"{name}\" 프로필을 삭제할까요?")) {
            self.st.config.borrow_mut().profiles.remove(i);
            self.save();
            self.refresh_profiles(None)?;
        }
        Ok(())
    }

    fn apply_selected(&self) -> w::AnyResult<()> {
        let Some(i) = self.selected_profile() else { return Ok(()) };
        if self.st.busy.get() {
            return Ok(());
        }
        let (p, plan) = {
            let cfg = self.st.config.borrow();
            let p = cfg.profiles[i].clone();
            let plan = p.apply_plan(&cfg.profiles, &cfg.applied_routes);
            (p, plan)
        };
        self.refresh_adapters()?;
        if !self.st.adapters.borrow().iter().any(|a| a.name == p.interface.trim()) {
            self.error_box(
                "적용 실패",
                &format!("인터페이스 \"{}\"를 찾을 수 없습니다.\n프로필을 편집해서 인터페이스를 다시 선택하세요.", p.interface),
            );
            return Ok(());
        }
        let errs = p.validate();
        if !errs.is_empty() {
            self.error_box("적용 실패", &errs.join("\n"));
            return Ok(());
        }
        // 적용 도중 종료돼도 다음에 정리할 수 있게 라우트를 먼저 기록
        {
            let mut cfg = self.st.config.borrow_mut();
            cfg.last_interface = p.interface.trim().to_string();
            cfg.record_pending(&p);
        }
        self.save();
        self.render_adapters()?;
        self.st.busy.set(true);
        self.update_buttons();
        self.set_status(&format!("\"{}\" 적용 중...", p.name));
        let wnd = self.wnd.clone();
        std::thread::spawn(move || {
            let res = net::execute(&plan);
            wnd.run_ui_thread(move || {
                MAIN.with(|m| {
                    if let Some(app) = m.borrow().as_ref() {
                        app.apply_done(&p, res);
                    }
                });
                Ok(())
            });
        });
        Ok(())
    }

    fn apply_done(&self, p: &Profile, res: Result<net::Applied, String>) {
        self.st.busy.set(false);
        self.update_buttons();
        let _ = self.refresh_adapters();
        let name = &p.name;
        if res.is_ok() {
            // 이전 라우트 정리가 끝났으므로 기록을 이번 것으로 바꾼다
            self.st.config.borrow_mut().record_applied(p);
            self.save();
        }
        match res {
            Ok(r) if !r.errors.is_empty() => {
                self.set_status(&format!("\"{name}\" 일부만 적용됨"));
                let msg = format!("\"{name}\"의 IP 설정은 적용됐지만 다음 항목은 실패했습니다.\n\n{}", r.errors.join("\n\n"));
                self.error_box("일부만 적용됨", &msg);
            }
            Ok(r) if r.routes == 0 => self.set_status(&format!("\"{name}\" 적용 완료")),
            Ok(r) => self.set_status(&format!("\"{name}\" 적용 완료 (임시 라우트 {}개 추가, 재부팅 시 사라짐)", r.routes)),
            Err(e) => {
                self.set_status(&format!("\"{name}\" 적용 실패"));
                self.error_box("적용 실패", &format!("\"{name}\" 적용 실패\n\n{e}"));
            }
        }
        if self.st.close_after_apply.get() {
            self.wnd.close();
        }
    }

    fn events(&self) {
        let me = self.clone();
        self.wnd.on().wm_create(move |_| {
            // 실행한 모니터 가운데에, 그 모니터 배율에 맞는 크기로 배치
            let dpi = scale::place_on_launch_monitor(me.wnd.hwnd(), W, H);
            me.apply_dpi(dpi);
            me.refresh_adapters()?;
            me.refresh_profiles(None)?;
            me.set_status("준비됨");
            me.status.parts().get(1).set_text(VERSION_TEXT)?;
            me.start_watch();
            Ok(0)
        });

        let me = self.clone();
        self.wnd.on().wm(co::WM::DPICHANGED, move |p| {
            scale::apply_suggested_rect(me.wnd.hwnd(), &p);
            me.apply_dpi(scale::dpi_from_wparam(&p));
            Ok(0)
        });

        let me = self.clone();
        self.wnd.on().wm_size(move |_| {
            me.layout();
            Ok(())
        });

        let me = self.clone();
        self.wnd.on().wm_get_min_max_info(move |p| {
            let dpi = me.dpi();
            p.info.ptMinTrackSize = w::POINT::with(sc(MIN_W, dpi), sc(MIN_H, dpi));
            Ok(())
        });

        // 적용 도중 닫으면 설정이 반만 바뀔 수 있으므로 끝난 뒤에 닫는다
        let me = self.clone();
        self.wnd.on().wm_close(move || {
            if me.st.busy.get() {
                me.st.close_after_apply.set(true);
                me.set_status("적용이 끝나면 닫습니다...");
            } else {
                me.wnd.hwnd().DestroyWindow()?;
            }
            Ok(())
        });

        let me = self.clone();
        self.btn_refresh.on().bn_clicked(move || {
            me.refresh_adapters()?;
            me.set_status("어댑터 상태를 새로 읽었습니다");
            Ok(())
        });

        let me = self.clone();
        self.chk_all_adapters.on().bn_clicked(move || me.render_adapters());

        let me = self.clone();
        self.btn_add.on().bn_clicked(move || me.open_editor(None));

        let me = self.clone();
        self.btn_edit.on().bn_clicked(move || me.open_editor(me.selected_profile()));

        let me = self.clone();
        self.btn_delete.on().bn_clicked(move || me.delete_selected());

        let me = self.clone();
        self.btn_apply.on().bn_clicked(move || me.apply_selected());

        let me = self.clone();
        self.lv_profiles.on().lvn_item_changed(move |_| {
            me.update_buttons();
            Ok(())
        });

        let me = self.clone();
        // 더블클릭 = 바로 적용(편집은 [편집] 버튼)
        self.lv_profiles.on().nm_dbl_clk(move |p| {
            if p.iItem >= 0 {
                me.apply_selected()?;
            }
            Ok(())
        });
    }
}
