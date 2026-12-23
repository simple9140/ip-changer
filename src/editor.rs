//! 프로필 편집 창(모달)

use crate::scale::{self, place, FontCache};
use ip_changer::net::{self, AdapterInfo};
use ip_changer::profile::{Profile, Route};
use std::cell::RefCell;
use std::rc::Rc;
use winsafe::{self as w, co, gui, prelude::*};

const W: i32 = 600; // 클라이언트 너비(96 DPI 기준)
const H: i32 = 572;
const M: i32 = 12;
const LBL_W: i32 = 96;
const FIELD_X: i32 = M + LBL_W + 4;
const FIELD_W: i32 = 240;
const ROW: i32 = 32;

struct State {
    profile: RefCell<Profile>,
    adapters: Vec<AdapterInfo>,
    /// 마지막으로 선택한 인터페이스(목록 맨 앞)
    last_interface: String,
    /// 콤보 항목 순서대로의 인터페이스 이름(표시 문자열엔 "(끊김)"이 붙을 수 있음)
    iface_names: RefCell<Vec<String>>,
    /// 부모(메인) 창: 위치·배율 기준
    owner: w::HWND,
    result: RefCell<Option<Profile>>,
    fonts: FontCache,
}

#[derive(Clone)]
struct Editor {
    wnd: gui::WindowModal,
    labels: Vec<gui::Label>,
    txt_name: gui::Edit,
    cmb_iface: gui::ComboBox,
    chk_all_ifaces: gui::CheckBox,
    rad_mode: gui::RadioGroup,
    txt_ip: gui::Edit,
    txt_mask: gui::Edit,
    txt_gw: gui::Edit,
    txt_dns1: gui::Edit,
    txt_dns2: gui::Edit,
    lbl_routes: gui::Label,
    lv_routes: gui::ListView,
    route_caps: Vec<gui::Label>,
    txt_rdest: gui::Edit,
    txt_rmask: gui::Edit,
    txt_rgw: gui::Edit,
    txt_rmetric: gui::Edit,
    btn_radd: gui::Button,
    btn_rmod: gui::Button,
    btn_rdel: gui::Button,
    btn_ok: gui::Button,
    btn_cancel: gui::Button,
    st: Rc<State>,
}

const ROUTE_COLS: [(&str, i32); 4] = [("대상 네트워크", 150), ("서브넷 마스크", 150), ("게이트웨이", 150), ("메트릭", 70)];

/// 편집 창을 띄우고, [저장]하면 새 프로필을 돌려준다.
pub fn show(
    parent: &impl GuiParent,
    title: &str,
    profile: Profile,
    adapters: &[AdapterInfo],
    last_interface: &str,
) -> Option<Profile> {
    let owner = unsafe { parent.hwnd().raw_copy() };
    let ed = Editor::new(title, profile, adapters, last_interface, owner);
    ed.events();
    let _ = ed.wnd.show_modal(parent);
    let r = ed.st.result.borrow_mut().take();
    r
}

fn label(wnd: &gui::WindowModal, text: &str) -> gui::Label {
    gui::Label::new(wnd, gui::LabelOpts { text, size: (10, 10), ..Default::default() })
}

fn edit(wnd: &gui::WindowModal) -> gui::Edit {
    gui::Edit::new(wnd, gui::EditOpts { width: 10, height: 10, ..Default::default() })
}

fn button(wnd: &gui::WindowModal, text: &str) -> gui::Button {
    gui::Button::new(wnd, gui::ButtonOpts { text, width: 10, height: 10, ..Default::default() })
}

impl Editor {
    fn new(title: &str, profile: Profile, adapters: &[AdapterInfo], last_interface: &str, owner: w::HWND) -> Self {
        let wnd = gui::WindowModal::new(gui::WindowModalOpts {
            title,
            size: gui::dpi(W, H),
            ..Default::default()
        });
        let labels = ["이름", "인터페이스", "방식", "IP 주소", "서브넷 마스크", "게이트웨이", "기본 DNS", "보조 DNS"]
            .iter()
            .map(|t| label(&wnd, t))
            .collect();
        let txt_name = edit(&wnd);
        let cmb_iface = gui::ComboBox::new(&wnd, gui::ComboBoxOpts { width: 10, ..Default::default() });
        let chk_all_ifaces =
            gui::CheckBox::new(&wnd, gui::CheckBoxOpts { text: "모든 인터페이스 표시", size: (10, 10), ..Default::default() });
        let rad_mode = gui::RadioGroup::new(
            &wnd,
            &[
                gui::RadioButtonOpts { text: "고정 IP", size: (10, 10), selected: true, ..Default::default() },
                gui::RadioButtonOpts { text: "DHCP (자동)", size: (10, 10), ..Default::default() },
            ],
        );
        let txt_ip = edit(&wnd);
        let txt_mask = edit(&wnd);
        let txt_gw = edit(&wnd);
        let txt_dns1 = edit(&wnd);
        let txt_dns2 = edit(&wnd);
        let lbl_routes = label(&wnd, "임시 라우트  (프로필 적용 시 추가, 재부팅하면 사라짐)");
        let cols: Vec<(&str, i32)> = ROUTE_COLS.iter().map(|(t, w)| (*t, gui::dpi_x(*w))).collect();
        let lv_routes = gui::ListView::new(
            &wnd,
            gui::ListViewOpts {
                size: (10, 10),
                control_style: co::LVS::REPORT | co::LVS::NOSORTHEADER | co::LVS::SHOWSELALWAYS | co::LVS::SINGLESEL,
                control_ex_style: co::LVS_EX::FULLROWSELECT | co::LVS_EX::GRIDLINES,
                columns: &cols,
                ..Default::default()
            },
        );
        let route_caps = ["대상 네트워크", "서브넷 마스크", "게이트웨이 (비우면 on-link)", "메트릭"]
            .iter()
            .map(|t| label(&wnd, t))
            .collect();
        let txt_rdest = edit(&wnd);
        let txt_rmask = edit(&wnd);
        let txt_rgw = edit(&wnd);
        let txt_rmetric = edit(&wnd);
        let btn_radd = button(&wnd, "라우트 추가");
        let btn_rmod = button(&wnd, "수정");
        let btn_rdel = button(&wnd, "삭제");
        let btn_ok = button(&wnd, "저장");
        let btn_cancel = button(&wnd, "취소");

        Self {
            wnd,
            labels,
            txt_name,
            cmb_iface,
            chk_all_ifaces,
            rad_mode,
            txt_ip,
            txt_mask,
            txt_gw,
            txt_dns1,
            txt_dns2,
            lbl_routes,
            lv_routes,
            route_caps,
            txt_rdest,
            txt_rmask,
            txt_rgw,
            txt_rmetric,
            btn_radd,
            btn_rmod,
            btn_rdel,
            btn_ok,
            btn_cancel,
            st: Rc::new(State {
                profile: RefCell::new(profile),
                adapters: adapters.to_vec(),
                last_interface: last_interface.to_string(),
                iface_names: RefCell::new(Vec::new()),
                owner,
                result: RefCell::new(None),
                fonts: FontCache::default(),
            }),
        }
    }

    fn layout(&self, dpi: u32) {
        // 작은 화면에서는 창이 H보다 낮게 만들어진다: 라우트 목록, 줄 간격 순으로 줄인다
        let client_h = self.wnd.hwnd().GetClientRect().map(|r| w::MulDiv(r.bottom, 96, dpi as i32)).unwrap_or(H);
        let short = (H - client_h).max(0);
        let row = ROW - ((short - 72 + 7) / 8).clamp(0, 5);
        let list_h = 120 - (short - (ROW - row) * 8).clamp(0, 72);
        for (i, l) in self.labels.iter().enumerate() {
            place(l.hwnd(), dpi, M, M + i as i32 * row + 4, LBL_W, 20);
        }
        let fy = |i: i32| M + i * row;
        place(self.txt_name.hwnd(), dpi, FIELD_X, fy(0), FIELD_W, 24);
        place(self.cmb_iface.hwnd(), dpi, FIELD_X, fy(1), FIELD_W, 300);
        place(self.chk_all_ifaces.hwnd(), dpi, FIELD_X + FIELD_W + 12, fy(1) + 2, 200, 22);
        place(self.rad_mode[0].hwnd(), dpi, FIELD_X, fy(2) + 2, 90, 22);
        place(self.rad_mode[1].hwnd(), dpi, FIELD_X + 100, fy(2) + 2, 130, 22);
        for (i, e) in [&self.txt_ip, &self.txt_mask, &self.txt_gw, &self.txt_dns1, &self.txt_dns2].iter().enumerate() {
            place(e.hwnd(), dpi, FIELD_X, fy(3 + i as i32), FIELD_W, 24);
        }
        let y = fy(8) + 8;
        place(self.lbl_routes.hwnd(), dpi, M, y, W - 2 * M, 20);
        place(self.lv_routes.hwnd(), dpi, M, y + 24, W - 2 * M, list_h);
        let cy = y + 24 + list_h + 8;
        let xs = [(M, 140), (M + 148, 140), (M + 296, 180), (M + 484, 60)];
        for (i, (x, w)) in xs.iter().enumerate() {
            place(self.route_caps[i].hwnd(), dpi, *x, cy, *w + 40, 18);
        }
        let iy = cy + 20;
        for (e, (x, w)) in [&self.txt_rdest, &self.txt_rmask, &self.txt_rgw, &self.txt_rmetric].iter().zip(xs) {
            place(e.hwnd(), dpi, x, iy, w, 24);
        }
        let by = iy + 32;
        place(self.btn_radd.hwnd(), dpi, M, by, 100, 28);
        place(self.btn_rmod.hwnd(), dpi, M + 108, by, 80, 28);
        place(self.btn_rdel.hwnd(), dpi, M + 196, by, 80, 28);
        place(self.btn_ok.hwnd(), dpi, W - M - 188, H - short - M - 30, 90, 30);
        place(self.btn_cancel.hwnd(), dpi, W - M - 90, H - short - M - 30, 90, 30);
        for (i, (_, w)) in ROUTE_COLS.iter().enumerate() {
            { let c = self.lv_routes.cols().get(i as _);
                let _ = c.set_width(scale::sc(*w, dpi));
            }
        }
    }

    fn apply_dpi(&self, dpi: u32) {
        self.st.fonts.apply(self.wnd.hwnd(), dpi);
        self.layout(dpi);
    }

    fn set_dhcp_enabled(&self) {
        let static_ip = self.rad_mode.selected_index() != Some(1);
        for e in [&self.txt_ip, &self.txt_mask, &self.txt_gw, &self.txt_dns1, &self.txt_dns2] {
            e.hwnd().EnableWindow(static_ip);
        }
    }

    fn fill(&self) -> w::AnyResult<()> {
        let p = self.st.profile.borrow().clone();
        self.txt_name.set_text(&p.name)?;
        self.fill_ifaces(&p.interface)?;
        self.rad_mode[if p.dhcp { 1 } else { 0 }].select(true);
        self.txt_ip.set_text(&p.ip)?;
        self.txt_mask.set_text(&p.mask)?;
        self.txt_gw.set_text(&p.gateway)?;
        self.txt_dns1.set_text(&p.dns1)?;
        self.txt_dns2.set_text(&p.dns2)?;
        self.clear_route_inputs()?;
        self.refresh_routes()?;
        self.set_dhcp_enabled();
        self.update_route_buttons();
        Ok(())
    }

    /// 인터페이스 콤보를 다시 채우고 `select`를 선택.
    /// 순서: 마지막 선택 → 이 프로필의 인터페이스 → 연결됨 → (체크 시) 나머지
    fn fill_ifaces(&self, select: &str) -> w::AnyResult<()> {
        let show_all = self.chk_all_ifaces.is_checked();
        let list = net::ordered(&self.st.adapters, &self.st.last_interface, select, show_all);
        let mut names: Vec<String> = list.iter().map(|a| a.name.clone()).collect();
        let mut labels: Vec<String> =
            list.iter().map(|a| if a.up { a.name.clone() } else { format!("{} (끊김)", a.name) }).collect();
        // 이 PC에 없는 인터페이스(다른 PC에서 만든 프로필 등)도 선택 상태 유지
        if !select.is_empty() && !names.iter().any(|n| n == select) {
            names.insert(0, select.to_string());
            labels.insert(0, format!("{select} (없음)"));
        }
        self.cmb_iface.items().delete_all();
        self.cmb_iface.items().add(&labels)?;
        let idx = names.iter().position(|n| n == select).or(if names.is_empty() { None } else { Some(0) });
        self.cmb_iface.items().select(idx.map(|i| i as u32));
        *self.st.iface_names.borrow_mut() = names;
        Ok(())
    }

    fn selected_iface(&self) -> String {
        self.cmb_iface
            .items()
            .selected_index()
            .and_then(|i| self.st.iface_names.borrow().get(i as usize).cloned())
            .unwrap_or_default()
    }

    fn refresh_routes(&self) -> w::AnyResult<()> {
        self.lv_routes.items().delete_all()?;
        for r in &self.st.profile.borrow().routes {
            let gw = if r.gateway.trim().is_empty() { "on-link" } else { r.gateway.as_str() };
            let metric = if r.metric.trim().is_empty() { "자동" } else { r.metric.as_str() };
            self.lv_routes.items().add(&[r.dest.as_str(), r.mask.as_str(), gw, metric], None, ())?;
        }
        Ok(())
    }

    fn selected_route(&self) -> Option<usize> {
        self.lv_routes.items().iter_selected().next().map(|i| i.index() as usize)
    }

    fn update_route_buttons(&self) {
        let sel = self.selected_route().is_some();
        self.btn_rmod.hwnd().EnableWindow(sel);
        self.btn_rdel.hwnd().EnableWindow(sel);
    }

    fn route_from_inputs(&self) -> w::AnyResult<Route> {
        Ok(Route {
            dest: self.txt_rdest.text()?.trim().to_string(),
            mask: self.txt_rmask.text()?.trim().to_string(),
            gateway: self.txt_rgw.text()?.trim().to_string(),
            metric: self.txt_rmetric.text()?.trim().to_string(),
        })
    }

    fn clear_route_inputs(&self) -> w::AnyResult<()> {
        self.txt_rdest.set_text("")?;
        self.txt_rmask.set_text("255.255.255.0")?;
        self.txt_rgw.set_text("")?;
        self.txt_rmetric.set_text("")?;
        Ok(())
    }

    /// 입력칸에 적었지만 [라우트 추가]나 [수정]을 누르지 않아 목록에 없는 라우트가 있는지
    fn has_unsaved_route(&self) -> w::AnyResult<bool> {
        let r = self.route_from_inputs()?;
        let empty = r.dest.is_empty() && r.gateway.is_empty() && r.metric.is_empty();
        Ok(!empty && !self.st.profile.borrow().trimmed().routes.contains(&r))
    }

    fn error_box(&self, msg: &str) {
        crate::popup::alert(self.wnd.hwnd(), "입력 오류", msg, crate::popup::Kind::Warning);
    }

    /// 입력칸의 라우트를 검증 후 index 위치에 넣음(None = 추가)
    fn put_route(&self, index: Option<usize>) -> w::AnyResult<()> {
        let r = self.route_from_inputs()?;
        let errs = r.validate(index.map(|i| i + 1).unwrap_or(self.st.profile.borrow().routes.len() + 1));
        if !errs.is_empty() {
            self.error_box(&errs.join("\n"));
            return Ok(());
        }
        {
            let mut p = self.st.profile.borrow_mut();
            match index {
                Some(i) => p.routes[i] = r,
                None => p.routes.push(r),
            }
        }
        self.refresh_routes()?;
        self.update_route_buttons();
        Ok(())
    }

    fn collect(&self) -> w::AnyResult<Profile> {
        let mut p = self.st.profile.borrow().clone();
        p.name = self.txt_name.text()?;
        p.interface = self.selected_iface();
        p.dhcp = self.rad_mode.selected_index() == Some(1);
        p.ip = self.txt_ip.text()?;
        p.mask = self.txt_mask.text()?;
        p.gateway = self.txt_gw.text()?;
        p.dns1 = self.txt_dns1.text()?;
        p.dns2 = self.txt_dns2.text()?;
        Ok(p.trimmed())
    }

    fn events(&self) {
        let me = self.clone();
        self.wnd.on().wm_create(move |_| {
            // 부모 창 모니터의 배율로 크기를 맞추고 부모 창 가운데에 배치
            let dpi = scale::center_on_owner(me.wnd.hwnd(), &me.st.owner, W, H);
            me.apply_dpi(dpi);
            me.fill()?;
            me.txt_name.focus()?;
            Ok(0)
        });

        let me = self.clone();
        self.wnd.on().wm(co::WM::DPICHANGED, move |p| {
            scale::apply_suggested_rect(me.wnd.hwnd(), &p);
            me.apply_dpi(scale::dpi_from_wparam(&p));
            Ok(0)
        });

        let me = self.clone();
        self.chk_all_ifaces.on().bn_clicked(move || {
            let cur = me.selected_iface();
            me.fill_ifaces(&cur)
        });

        let me = self.clone();
        self.rad_mode.on().bn_clicked(move || {
            me.set_dhcp_enabled();
            Ok(())
        });

        let me = self.clone();
        self.lv_routes.on().lvn_item_changed(move |_| {
            me.update_route_buttons();
            if let Some(i) = me.selected_route() {
                let r = me.st.profile.borrow().routes[i].clone();
                me.txt_rdest.set_text(&r.dest)?;
                me.txt_rmask.set_text(&r.mask)?;
                me.txt_rgw.set_text(&r.gateway)?;
                me.txt_rmetric.set_text(&r.metric)?;
            }
            Ok(())
        });

        let me = self.clone();
        self.btn_radd.on().bn_clicked(move || me.put_route(None));

        let me = self.clone();
        self.btn_rmod.on().bn_clicked(move || match me.selected_route() {
            Some(i) => me.put_route(Some(i)),
            None => Ok(()),
        });

        let me = self.clone();
        self.btn_rdel.on().bn_clicked(move || {
            if let Some(i) = me.selected_route() {
                me.st.profile.borrow_mut().routes.remove(i);
                me.refresh_routes()?;
                me.clear_route_inputs()?;
                me.update_route_buttons();
            }
            Ok(())
        });

        let me = self.clone();
        self.btn_ok.on().bn_clicked(move || {
            let p = me.collect()?;
            let errs = p.validate();
            if !errs.is_empty() {
                me.error_box(&errs.join("\n"));
                return Ok(());
            }
            if me.has_unsaved_route()?
                && !crate::popup::confirm(
                    me.wnd.hwnd(),
                    "추가하지 않은 라우트",
                    "입력칸에 적은 라우트가 목록에 없습니다.\n[라우트 추가]나 [수정]을 눌러야 저장됩니다.\n\n이 내용을 버리고 저장할까요?",
                )
            {
                return Ok(());
            }
            *me.st.result.borrow_mut() = Some(p);
            me.wnd.close();
            Ok(())
        });

        let me = self.clone();
        self.btn_cancel.on().bn_clicked(move || {
            me.wnd.close();
            Ok(())
        });

        // ESC = 취소
        let me = self.clone();
        self.wnd.on().wm_command_acc_menu(co::DLGID::CANCEL, move || {
            me.wnd.close();
            Ok(())
        });
    }
}
