// 릴리스 빌드에서 콘솔 창 숨김
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use ip_changer::net::{self, AdapterInfo};
use ip_changer::profile::{Config, Profile, Route};
use std::sync::mpsc::{channel, Receiver};

const GREEN: egui::Color32 = egui::Color32::from_rgb(40, 160, 70);
const RED: egui::Color32 = egui::Color32::from_rgb(220, 50, 50);
const ORANGE: egui::Color32 = egui::Color32::from_rgb(220, 140, 0);

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("IP 변경기")
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([600.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("IP 변경기", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

/// 시스템 맑은 고딕을 불러와 한글 표시
fn setup_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let path = std::path::Path::new(&windir).join(r"Fonts\malgun.ttf");
    if let Ok(bytes) = std::fs::read(path) {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "malgun".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().insert(0, "malgun".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}

enum Status {
    None,
    Info(String),
    Ok(String),
    Err(String),
}

struct Editor {
    index: Option<usize>, // None = 새 프로필
    profile: Profile,
    errors: Vec<String>,
}

struct App {
    config: Config,
    adapters: Vec<AdapterInfo>,
    status: Status,
    editor: Option<Editor>,
    applying: Option<(String, Receiver<Result<usize, String>>)>,
    confirm_delete: Option<usize>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        let (config, status) = match Config::load() {
            Ok(c) => (c, Status::None),
            Err(e) => (Config::default(), Status::Err(e)),
        };
        let mut app = Self {
            config,
            adapters: Vec::new(),
            status,
            editor: None,
            applying: None,
            confirm_delete: None,
        };
        app.refresh_adapters();
        app
    }

    fn refresh_adapters(&mut self) {
        match net::list_adapters() {
            Ok(a) => self.adapters = a,
            Err(e) => self.status = Status::Err(e),
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.config.save() {
            self.status = Status::Err(e);
        }
    }

    fn apply(&mut self, idx: usize, ctx: &egui::Context) {
        let p = self.config.profiles[idx].clone();
        self.refresh_adapters();
        if !self.adapters.iter().any(|a| a.name == p.interface.trim()) {
            self.status = Status::Err(format!(
                "인터페이스 \"{}\"를 찾을 수 없습니다. 프로필을 편집해서 인터페이스를 다시 선택하세요.",
                p.interface
            ));
            return;
        }
        let errs = p.validate();
        if !errs.is_empty() {
            self.status = Status::Err(errs.join("\n"));
            return;
        }
        let plan = p.apply_plan(&self.config.profiles);
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(net::execute(&plan));
            ctx2.request_repaint();
        });
        self.status = Status::Info(format!("\"{}\" 적용 중...", p.name));
        self.applying = Some((p.name, rx));
    }

    fn poll_apply(&mut self) {
        if let Some((name, rx)) = &self.applying {
            if let Ok(res) = rx.try_recv() {
                self.status = match res {
                    Ok(0) => Status::Ok(format!("\"{name}\" 적용 완료")),
                    Ok(n) => Status::Ok(format!("\"{name}\" 적용 완료 (임시 라우트 {n}개 추가, 재부팅 시 사라짐)")),
                    Err(e) => Status::Err(format!("\"{name}\" 적용 실패\n{e}")),
                };
                self.applying = None;
                self.refresh_adapters();
            }
        }
    }

    fn adapters_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("현재 어댑터 상태");
            if ui.button("새로고침").clicked() {
                self.refresh_adapters();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("adapters")
            .auto_shrink([false, false])
            .max_height(150.0)
            .show(ui, |ui| {
                egui::Grid::new("adapter_grid").striped(true).num_columns(5).show(ui, |ui| {
                    ui.strong("이름");
                    ui.strong("상태");
                    ui.strong("IPv4");
                    ui.strong("게이트웨이");
                    ui.strong("DNS");
                    ui.end_row();
                    for a in &self.adapters {
                        ui.label(&a.name).on_hover_text(&a.description);
                        if a.up {
                            ui.colored_label(GREEN, "연결됨");
                        } else {
                            ui.weak("끊김");
                        }
                        ui.label(a.ipv4.join(", "));
                        ui.label(a.gateways.join(", "));
                        ui.label(a.dns.join(", "));
                        ui.end_row();
                    }
                });
            });
    }

    fn profiles_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("프로필");
            if ui.button("+ 추가").clicked() {
                let iface = self.adapters.iter().find(|a| a.up).map(|a| a.name.clone()).unwrap_or_default();
                self.editor = Some(Editor {
                    index: None,
                    profile: Profile { interface: iface, mask: "255.255.255.0".into(), ..Default::default() },
                    errors: Vec::new(),
                });
            }
        });
        if self.config.profiles.is_empty() {
            ui.weak("저장된 프로필이 없습니다. [추가]를 눌러 만드세요.");
        }
        let busy = self.applying.is_some();
        let mut apply_idx = None;
        let mut edit_idx = None;
        let mut delete_idx = None;
        egui::ScrollArea::vertical().id_salt("profiles").auto_shrink([false, false]).show(ui, |ui| {
            for (i, p) in self.config.profiles.iter().enumerate() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy, egui::Button::new("▶ 적용").min_size([64.0, 32.0].into())).clicked() {
                            apply_idx = Some(i);
                        }
                        ui.vertical(|ui| {
                            ui.strong(format!("{}  [{}]", p.name, p.interface));
                            ui.label(p.summary());
                            if !p.routes.is_empty() {
                                let list = p.routes.iter().map(Route::label).collect::<Vec<_>>().join("\n");
                                ui.weak(format!("임시 라우트 {}개", p.routes.len())).on_hover_text(list);
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("삭제").clicked() {
                                delete_idx = Some(i);
                            }
                            if ui.button("편집").clicked() {
                                edit_idx = Some(i);
                            }
                        });
                    });
                });
            }
        });
        if let Some(i) = apply_idx {
            let ctx = ui.ctx().clone();
            self.apply(i, &ctx);
        }
        if let Some(i) = edit_idx {
            self.editor = Some(Editor { index: Some(i), profile: self.config.profiles[i].clone(), errors: Vec::new() });
        }
        if let Some(i) = delete_idx {
            self.confirm_delete = Some(i);
        }
    }

    fn editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.editor.take() else { return };
        let mut keep = true;
        let mut save = false;
        let title = if ed.index.is_some() { "프로필 편집" } else { "새 프로필" };
        let max_h = ctx.content_rect().height() - 80.0;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .min_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(max_h.max(200.0)).show(ui, |ui| {
                    Self::editor_body(ui, &mut ed.profile, &self.adapters);
                });
                if !ed.profile.interface.is_empty() && !self.adapters.iter().any(|a| a.name == ed.profile.interface) {
                    ui.colored_label(ORANGE, "주의: 이 PC에 없는 인터페이스입니다.");
                }
                for e in &ed.errors {
                    ui.colored_label(RED, e);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("저장").clicked() {
                        save = true;
                    }
                    if ui.button("취소").clicked() {
                        keep = false;
                    }
                });
            });
        if save {
            ed.errors = ed.profile.validate();
            if ed.errors.is_empty() {
                let p = ed.profile.trimmed();
                match ed.index {
                    Some(i) => self.config.profiles[i] = p,
                    None => self.config.profiles.push(p),
                }
                self.save();
                keep = false;
            }
        }
        if keep {
            self.editor = Some(ed);
        }
    }

    fn editor_body(ui: &mut egui::Ui, p: &mut Profile, adapters: &[AdapterInfo]) {
        egui::Grid::new("editor_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("이름");
            ui.text_edit_singleline(&mut p.name);
            ui.end_row();

            ui.label("인터페이스");
            egui::ComboBox::from_id_salt("iface")
                .width(220.0)
                .selected_text(if p.interface.is_empty() { "(선택)".to_string() } else { p.interface.clone() })
                .show_ui(ui, |ui| {
                    for a in adapters {
                        let label = if a.up { a.name.clone() } else { format!("{} (끊김)", a.name) };
                        ui.selectable_value(&mut p.interface, a.name.clone(), label).on_hover_text(&a.description);
                    }
                });
            ui.end_row();

            ui.label("방식");
            ui.horizontal(|ui| {
                ui.radio_value(&mut p.dhcp, false, "고정 IP");
                ui.radio_value(&mut p.dhcp, true, "DHCP (자동)");
            });
            ui.end_row();

            let enabled = !p.dhcp;
            for (label, field, hint) in [
                ("IP 주소", &mut p.ip, "예: 192.168.0.50"),
                ("서브넷 마스크", &mut p.mask, "예: 255.255.255.0"),
                ("게이트웨이", &mut p.gateway, "비워둘 수 있음"),
                ("기본 DNS", &mut p.dns1, "비워둘 수 있음"),
                ("보조 DNS", &mut p.dns2, "비워둘 수 있음"),
            ] {
                ui.add_enabled(enabled, egui::Label::new(label));
                ui.add_enabled(enabled, egui::TextEdit::singleline(field).hint_text(hint));
                ui.end_row();
            }
        });

        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("임시 라우트");
            ui.weak("(프로필 적용 시 추가, 재부팅하면 사라짐)");
        });
        let mut remove = None;
        if !p.routes.is_empty() {
            egui::Grid::new("route_grid").num_columns(5).spacing([6.0, 6.0]).min_col_width(40.0).show(ui, |ui| {
                ui.weak("대상 네트워크");
                ui.weak("서브넷 마스크");
                ui.weak("게이트웨이");
                ui.weak("메트릭");
                ui.label("");
                ui.end_row();
                for (i, r) in p.routes.iter_mut().enumerate() {
                    let h = ui.spacing().interact_size.y;
                    ui.add_sized([130.0, h], egui::TextEdit::singleline(&mut r.dest).hint_text("10.0.0.0"));
                    ui.add_sized([130.0, h], egui::TextEdit::singleline(&mut r.mask).hint_text("255.0.0.0"));
                    ui.add_sized([130.0, h], egui::TextEdit::singleline(&mut r.gateway).hint_text("비우면 on-link"));
                    ui.add_sized([56.0, h], egui::TextEdit::singleline(&mut r.metric).hint_text("자동"));
                    if ui.button("×").on_hover_text("이 라우트 삭제").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        }
        if let Some(i) = remove {
            p.routes.remove(i);
        }
        if ui.button("+ 라우트 추가").clicked() {
            let gw = if p.dhcp { String::new() } else { p.gateway.clone() };
            p.routes.push(Route { mask: "255.255.255.0".into(), gateway: gw, ..Default::default() });
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(i) = self.confirm_delete else { return };
        let name = self.config.profiles.get(i).map(|p| p.name.clone()).unwrap_or_default();
        egui::Window::new("삭제 확인")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("\"{name}\" 프로필을 삭제할까요?"));
                ui.horizontal(|ui| {
                    if ui.button("삭제").clicked() {
                        self.config.profiles.remove(i);
                        self.save();
                        self.confirm_delete = None;
                    }
                    if ui.button("취소").clicked() {
                        self.confirm_delete = None;
                    }
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_apply();
        let modal = self.editor.is_some() || self.confirm_delete.is_some();

        egui::Panel::bottom("status").resizable(false).show(ui, |ui| {
            ui.add_space(4.0);
            match &self.status {
                Status::None => {
                    ui.weak("준비됨");
                }
                Status::Info(s) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(s);
                    });
                }
                Status::Ok(s) => {
                    ui.colored_label(GREEN, format!("완료: {s}"));
                }
                Status::Err(s) => {
                    ui.colored_label(RED, format!("오류: {s}"));
                }
            }
            ui.add_space(4.0);
        });

        egui::Panel::top("adapters").resizable(false).show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| self.adapters_panel(ui));
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| self.profiles_panel(ui));
        });

        self.editor_window(&ctx);
        self.delete_window(&ctx);
    }
}
