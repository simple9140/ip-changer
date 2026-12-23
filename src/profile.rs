use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub interface: String,
    pub dhcp: bool,
    pub ip: String,
    pub mask: String,
    pub gateway: String,
    pub dns1: String,
    pub dns2: String,
    /// 임시 라우트(재부팅 시 사라짐, store=active)
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub dest: String,
    pub mask: String,
    /// 비우면 on-link
    pub gateway: String,
    /// 비우면 자동
    pub metric: String,
}

impl Route {
    fn prefix(&self) -> String {
        let len = self
            .mask
            .trim()
            .parse::<Ipv4Addr>()
            .map(|m| u32::from(m).count_ones())
            .unwrap_or(32);
        format!("prefix={}/{len}", self.dest.trim())
    }

    fn base_args(&self, verb: &str, interface: &str) -> Vec<String> {
        let mut v: Vec<String> = ["interface", "ipv4", verb, "route"].iter().map(|s| s.to_string()).collect();
        v.push(self.prefix());
        v.push(format!("interface={}", interface.trim()));
        if !self.gateway.trim().is_empty() {
            v.push(format!("nexthop={}", self.gateway.trim()));
        }
        v
    }

    /// 같은 라우트를 지우는 명령(이미 있으면 add가 실패하므로 먼저 실행, 오류 무시)
    pub fn delete_cmd(&self, interface: &str) -> Vec<String> {
        let mut v = self.base_args("delete", interface);
        v.push("store=active".into());
        v
    }

    pub fn add_cmd(&self, interface: &str) -> Vec<String> {
        let mut v = self.base_args("add", interface);
        if !self.metric.trim().is_empty() {
            v.push(format!("metric={}", self.metric.trim()));
        }
        v.push("store=active".into());
        v
    }

    pub fn label(&self) -> String {
        let via = if self.gateway.trim().is_empty() { "on-link".to_string() } else { self.gateway.trim().to_string() };
        format!("{}/{} → {}", self.dest.trim(), self.mask.trim(), via)
    }

    /// 라우트 하나 검증(n = 표시용 번호)
    pub fn validate(&self, n: usize) -> Vec<String> {
        let mut errs = Vec::new();
        let tag = format!("라우트 {n}:");
        let dest = parse_ip(&format!("{tag} 대상 네트워크"), &self.dest);
        let mask = parse_ip(&format!("{tag} 서브넷 마스크"), &self.mask);
        match (&dest, &mask) {
            (Ok(d), Ok(m)) => {
                if !is_valid_mask(*m) && u32::from(*m) != 0 {
                    errs.push(format!("{tag} 서브넷 마스크 값이 올바르지 않습니다: {m}"));
                } else if u32::from(*d) & u32::from(*m) != u32::from(*d) {
                    let net = Ipv4Addr::from(u32::from(*d) & u32::from(*m));
                    errs.push(format!("{tag} 대상 {d}는 마스크 {m}의 네트워크 주소가 아닙니다 (예: {net})"));
                }
            }
            _ => {
                if let Err(e) = dest { errs.push(e) }
                if let Err(e) = mask { errs.push(e) }
            }
        }
        if !self.gateway.trim().is_empty() {
            if let Err(e) = parse_ip(&format!("{tag} 게이트웨이"), &self.gateway) {
                errs.push(e);
            }
        }
        if !self.metric.trim().is_empty() {
            match self.metric.trim().parse::<u32>() {
                Ok(m) if (1..=9999).contains(&m) => {}
                _ => errs.push(format!("{tag} 메트릭은 1~9999 사이 숫자여야 합니다")),
            }
        }
        errs
    }

    fn trimmed(&self) -> Route {
        Route {
            dest: self.dest.trim().into(),
            mask: self.mask.trim().into(),
            gateway: self.gateway.trim().into(),
            metric: self.metric.trim().into(),
        }
    }
}

/// 프로필 적용 계획
#[derive(Debug, Default)]
pub struct ApplyPlan {
    /// 같은 인터페이스를 쓰는 다른 프로필의 임시 라우트 제거(오류 무시)
    /// (삭제, 되살리기) 쌍. IP 설정에 실패하면 실제로 지운 것을 되살린다
    pub cleanup: Vec<(Vec<String>, Vec<String>)>,
    /// IP/DNS 설정. 첫 명령(주소)이 실패하면 중단
    pub main: Vec<Vec<String>>,
    /// (삭제, 추가) 쌍. 삭제 오류는 무시, 추가는 재시도
    pub routes: Vec<(Vec<String>, Vec<String>)>,
}

/// 실제로 적용한 임시 라우트 기록. 프로필을 삭제·수정한 뒤에도 정리할 수 있게 따로 남긴다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppliedRoute {
    pub interface: String,
    pub route: Route,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 마지막으로 선택(저장·적용)한 인터페이스. 목록 맨 앞에 보여주고 새 프로필 기본값으로 씀.
    /// (TOML에서 테이블 배열보다 앞에 와야 하므로 profiles보다 먼저 선언)
    pub last_interface: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub applied_routes: Vec<AppliedRoute>,
    pub profiles: Vec<Profile>,
}

/// exe와 같은 폴더의 profiles.toml
pub fn config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("profiles.toml")
}

/// 저장 중에 꺼져도 기존 파일이 깨지지 않도록 임시 파일에 다 쓴 뒤 한 번에 교체한다.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let replace = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        // OneDrive·백신이 파일을 잠깐 잡고 있을 수 있어 짧게 재시도
        let mut left = 10;
        loop {
            match std::fs::rename(&tmp, path) {
                Err(_) if left > 0 => {
                    left -= 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                r => return r,
            }
        }
    };
    let res = replace();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// 읽지 못한 설정 파일을 덮어쓰지 않도록 `profiles.toml.bak`(있으면 `.bak2`, `.bak3`…)으로 옮긴다.
/// 원본이 없으면 None.
pub fn set_aside(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let candidate = |n: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(if n == 1 { ".bak".to_string() } else { format!(".bak{n}") });
        PathBuf::from(name)
    };
    let backup = (1..).map(candidate).find(|p| !p.exists()).unwrap();
    std::fs::rename(path, &backup)
        .map_err(|e| format!("기존 설정 파일을 보관할 수 없어 저장하지 않았습니다 ({}): {e}", path.display()))?;
    Ok(Some(backup))
}

impl Config {
    /// 프로필 적용 직전에 호출: 이번에 추가할 라우트를 기록에 더한다.
    /// 이전 기록은 정리가 끝날 때(`record_applied`)까지 남겨, 중간에 멈춰도 다음에 정리할 수 있게 한다.
    pub fn record_pending(&mut self, p: &Profile) {
        for r in &p.routes {
            let a = AppliedRoute { interface: p.interface.trim().to_string(), route: r.trimmed() };
            if !self.applied_routes.contains(&a) {
                self.applied_routes.push(a);
            }
        }
    }

    /// IP 설정에 성공한 뒤 호출: 이 인터페이스의 라우트 기록을 이번에 추가한 것으로 교체
    pub fn record_applied(&mut self, p: &Profile) {
        let iface = p.interface.trim();
        self.applied_routes.retain(|a| a.interface != iface);
        self.applied_routes
            .extend(p.routes.iter().map(|r| AppliedRoute { interface: iface.to_string(), route: r.trimmed() }));
    }

    pub fn load() -> Result<Self, String> {
        let path = config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("설정 파일을 읽을 수 없습니다 ({}): {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("설정 파일 형식 오류 ({}): {e}", path.display()))
    }

    /// 메모장 등이 붙이는 UTF-8 BOM은 무시하고 읽음
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        let text = toml::to_string_pretty(self).map_err(|e| format!("설정 직렬화 실패: {e}"))?;
        write_atomic(&path, &text)
            .map_err(|e| format!("설정 파일을 저장할 수 없습니다 ({}): {e}", path.display()))
    }
}

fn parse_ip(label: &str, s: &str) -> Result<Ipv4Addr, String> {
    s.trim()
        .parse::<Ipv4Addr>()
        .map_err(|_| format!("{label} 형식이 올바르지 않습니다: \"{}\"", s.trim()))
}

/// PC나 게이트웨이의 주소로 쓸 수 있는 값인지 (0.x, 127.x, 224.x 이상은 불가)
fn check_host(label: &str, a: Ipv4Addr) -> Result<(), String> {
    match a.octets()[0] {
        0 | 127 | 224..=255 => Err(format!("{label}로 쓸 수 없는 값입니다: {a}")),
        _ => Ok(()),
    }
}

/// 네트워크 주소나 브로드캐스트 주소인지. /31, /32에는 그런 구분이 없다.
fn is_network_or_broadcast(a: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let host = u32::from(a) & !u32::from(mask);
    !u32::from(mask) > 1 && (host == 0 || host == !u32::from(mask))
}

fn is_valid_mask(m: Ipv4Addr) -> bool {
    let v = u32::from(m);
    let inv = !v;
    v != 0 && (inv & inv.wrapping_add(1)) == 0
}

impl Profile {
    /// 저장 전 입력 검증. 오류 메시지 목록을 돌려줌(비어 있으면 통과).
    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.name.trim().is_empty() {
            errs.push("프로필 이름을 입력하세요.".into());
        }
        if self.interface.trim().is_empty() {
            errs.push("인터페이스를 선택하세요.".into());
        }
        for (i, r) in self.routes.iter().enumerate() {
            errs.extend(r.validate(i + 1));
        }
        if self.dhcp {
            return errs;
        }
        // 형식이 맞고 주소로 쓸 수 있는 값
        let mut host = |label: &str, s: &str| match parse_ip(label, s).and_then(|a| check_host(label, a).map(|_| a)) {
            Ok(a) => Some(a),
            Err(e) => {
                errs.push(e);
                None
            }
        };
        let ip = host("IP 주소", &self.ip);
        let gw = if self.gateway.trim().is_empty() { None } else { host("게이트웨이", &self.gateway) };
        let mask = match parse_ip("서브넷 마스크", &self.mask) {
            Ok(m) if !is_valid_mask(m) => {
                errs.push(format!("서브넷 마스크 값이 올바르지 않습니다: {m}"));
                None
            }
            Ok(m) => Some(m),
            Err(e) => {
                errs.push(e);
                None
            }
        };
        if let (Some(ip), Some(m)) = (ip, mask) {
            if is_network_or_broadcast(ip, m) {
                errs.push(format!("IP 주소 {ip}는 마스크 {m}의 네트워크/브로드캐스트 주소라서 쓸 수 없습니다."));
            }
        }
        if let (Some(ip), Some(gw)) = (ip, gw) {
            if ip == gw {
                errs.push("게이트웨이가 IP 주소와 같습니다.".into());
            } else if let Some(m) = mask {
                // /31, /32는 게이트웨이가 범위 밖에 있는 구성이 실제로 쓰이므로 막지 않는다
                if !u32::from(m) > 1 && (u32::from(ip) ^ u32::from(gw)) & u32::from(m) != 0 {
                    errs.push(format!("게이트웨이 {gw}가 IP 주소와 같은 네트워크에 있지 않습니다 (마스크 {m})."));
                } else if is_network_or_broadcast(gw, m) {
                    errs.push(format!("게이트웨이 {gw}는 네트워크/브로드캐스트 주소라서 쓸 수 없습니다."));
                }
            }
        }
        if !self.dns1.trim().is_empty() {
            if let Err(e) = parse_ip("기본 DNS", &self.dns1) {
                errs.push(e);
            }
        }
        if !self.dns2.trim().is_empty() {
            if self.dns1.trim().is_empty() {
                errs.push("보조 DNS만 입력할 수는 없습니다. 기본 DNS를 먼저 입력하세요.".into());
            } else if let Err(e) = parse_ip("보조 DNS", &self.dns2) {
                errs.push(e);
            }
        }
        errs
    }

    /// 프로필을 적용할 netsh 명령(인자 목록) 생성
    pub fn netsh_commands(&self) -> Vec<Vec<String>> {
        let name = format!("name={}", self.interface.trim());
        let s = |x: &str| x.to_string();
        if self.dhcp {
            return vec![
                vec![s("interface"), s("ipv4"), s("set"), s("address"), name.clone(), s("source=dhcp")],
                vec![s("interface"), s("ipv4"), s("set"), s("dnsservers"), name, s("source=dhcp")],
            ];
        }
        let gw = if self.gateway.trim().is_empty() {
            "none".to_string()
        } else {
            self.gateway.trim().to_string()
        };
        let mut cmds = vec![vec![
            s("interface"),
            s("ipv4"),
            s("set"),
            s("address"),
            name.clone(),
            s("source=static"),
            format!("address={}", self.ip.trim()),
            format!("mask={}", self.mask.trim()),
            format!("gateway={gw}"),
        ]];
        if self.dns1.trim().is_empty() {
            cmds.push(vec![
                s("interface"), s("ipv4"), s("set"), s("dnsservers"), name.clone(),
                s("source=static"), s("address=none"), s("validate=no"),
            ]);
        } else {
            cmds.push(vec![
                s("interface"), s("ipv4"), s("set"), s("dnsservers"), name.clone(),
                s("source=static"), format!("address={}", self.dns1.trim()),
                s("register=primary"), s("validate=no"),
            ]);
            if !self.dns2.trim().is_empty() {
                cmds.push(vec![
                    s("interface"), s("ipv4"), s("add"), s("dnsservers"), name,
                    format!("address={}", self.dns2.trim()), s("index=2"), s("validate=no"),
                ]);
            }
        }
        cmds
    }

    /// 공백 정리한 복사본
    pub fn trimmed(&self) -> Profile {
        let t = |s: &String| s.trim().to_string();
        Profile {
            name: t(&self.name),
            interface: t(&self.interface),
            dhcp: self.dhcp,
            ip: t(&self.ip),
            mask: t(&self.mask),
            gateway: t(&self.gateway),
            dns1: t(&self.dns1),
            dns2: t(&self.dns2),
            routes: self.routes.iter().map(Route::trimmed).collect(),
        }
    }

    /// 이 프로필을 적용하는 전체 계획. `others`는 저장된 전체 프로필(자기 자신 포함 가능),
    /// `applied`는 이전에 실제로 적용한 라우트 기록(삭제·수정된 프로필의 라우트 정리용).
    pub fn apply_plan(&self, others: &[Profile], applied: &[AppliedRoute]) -> ApplyPlan {
        let iface = self.interface.trim();
        let mut cleanup = Vec::new();
        let saved = others.iter().filter(|o| o.interface.trim() == iface).flat_map(|o| &o.routes);
        let recorded = applied.iter().filter(|a| a.interface.trim() == iface).map(|a| &a.route);
        for r in saved.chain(recorded) {
            // 이번 프로필에도 같은 라우트가 있으면 아래에서 다시 처리하므로 건너뜀
            if self.routes.iter().any(|x| x.trimmed() == r.trimmed()) {
                continue;
            }
            let cmd = (r.delete_cmd(iface), r.add_cmd(iface));
            if !cleanup.iter().any(|(del, _)| *del == cmd.0) {
                cleanup.push(cmd);
            }
        }
        ApplyPlan {
            cleanup,
            main: self.netsh_commands(),
            routes: self.routes.iter().map(|r| (r.delete_cmd(iface), r.add_cmd(iface))).collect(),
        }
    }

    pub fn summary(&self) -> String {
        if self.dhcp {
            "DHCP (자동)".into()
        } else {
            let mut s = format!("{} / {}", self.ip.trim(), self.mask.trim());
            if !self.gateway.trim().is_empty() {
                s += &format!("  GW {}", self.gateway.trim());
            }
            if !self.dns1.trim().is_empty() {
                s += &format!("  DNS {}", self.dns1.trim());
                if !self.dns2.trim().is_empty() {
                    s += &format!(", {}", self.dns2.trim());
                }
            }
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn static_profile() -> Profile {
        Profile {
            name: "회사".into(),
            interface: "이더넷 2".into(),
            dhcp: false,
            ip: "192.168.0.50".into(),
            mask: "255.255.255.0".into(),
            gateway: "192.168.0.1".into(),
            dns1: "8.8.8.8".into(),
            dns2: "1.1.1.1".into(),
            routes: vec![Route {
                dest: "10.10.0.0".into(),
                mask: "255.255.0.0".into(),
                gateway: "192.168.0.254".into(),
                metric: "10".into(),
            }],
        }
    }

    #[test]
    fn route_commands() {
        let p = static_profile();
        let r = &p.routes[0];
        assert_eq!(
            r.add_cmd(&p.interface).join(" "),
            "interface ipv4 add route prefix=10.10.0.0/16 interface=이더넷 2 nexthop=192.168.0.254 metric=10 store=active"
        );
        assert_eq!(
            r.delete_cmd(&p.interface).join(" "),
            "interface ipv4 delete route prefix=10.10.0.0/16 interface=이더넷 2 nexthop=192.168.0.254 store=active"
        );
        let onlink = Route { dest: "172.16.5.0".into(), mask: "255.255.255.0".into(), ..Default::default() };
        assert_eq!(
            onlink.add_cmd("eth0").join(" "),
            "interface ipv4 add route prefix=172.16.5.0/24 interface=eth0 store=active"
        );
    }

    #[test]
    fn route_validation() {
        let mut p = static_profile();
        p.routes.push(Route { dest: "10.1.2.3".into(), mask: "255.255.0.0".into(), ..Default::default() });
        p.routes.push(Route { dest: "10.2.0.0".into(), mask: "255.255.0.0".into(), metric: "0".into(), ..Default::default() });
        let errs = p.validate();
        assert_eq!(errs.len(), 2, "{errs:?}");
        assert!(errs[0].contains("10.1.0.0"));
    }

    #[test]
    fn plan_cleans_other_profiles_routes() {
        let a = static_profile();
        let mut b = static_profile();
        b.name = "다른".into();
        b.routes = vec![
            Route { dest: "10.20.0.0".into(), mask: "255.255.0.0".into(), gateway: "192.168.0.254".into(), ..Default::default() },
            a.routes[0].clone(),
        ];
        let mut c = static_profile();
        c.interface = "Wi-Fi".into();
        c.routes[0].dest = "10.30.0.0".into();
        let plan = a.apply_plan(&[a.clone(), b, c], &[]);
        // b의 10.20(같은 인터페이스)만 정리, a와 겹치는 라우트·다른 인터페이스(c)는 제외
        assert_eq!(plan.cleanup.len(), 1);
        assert!(plan.cleanup[0].0.join(" ").contains("prefix=10.20.0.0/16"));
        assert_eq!(plan.main.len(), 3);
        assert_eq!(plan.routes.len(), 1);
    }

    #[test]
    fn plan_cleans_routes_of_deleted_or_edited_profile() {
        let old = static_profile();
        let mut cfg = Config { profiles: vec![old.clone()], ..Default::default() };
        cfg.record_applied(&old);
        // 라우트를 지우도록 수정한 뒤 다시 적용
        let mut edited = old.clone();
        edited.routes.clear();
        cfg.profiles[0] = edited.clone();
        let plan = edited.apply_plan(&cfg.profiles, &cfg.applied_routes);
        assert_eq!(plan.cleanup, [(old.routes[0].delete_cmd("이더넷 2"), old.routes[0].add_cmd("이더넷 2"))]);
        // 프로필을 삭제하고 다른 프로필을 적용해도 정리됨, 다른 인터페이스는 건드리지 않음
        let dhcp = Profile { interface: "이더넷 2".into(), dhcp: true, ..Default::default() };
        let wifi = Profile { interface: "Wi-Fi".into(), dhcp: true, ..Default::default() };
        assert_eq!(dhcp.apply_plan(&[], &cfg.applied_routes).cleanup.len(), 1);
        assert!(wifi.apply_plan(&[], &cfg.applied_routes).cleanup.is_empty());
        // 다시 적용해도 기록이 쌓이지 않고, 라우트 없는 프로필을 적용하면 비워짐
        cfg.record_applied(&old);
        assert_eq!(cfg.applied_routes.len(), 1);
        cfg.record_applied(&wifi);
        assert_eq!(cfg.applied_routes.len(), 1);
        cfg.record_applied(&dhcp);
        assert!(cfg.applied_routes.is_empty());
    }

    #[test]
    fn validation_checks_address_ranges() {
        let errs = |ip: &str, mask: &str, gateway: &str| {
            Profile { ip: ip.into(), mask: mask.into(), gateway: gateway.into(), ..static_profile() }.validate()
        };
        assert!(errs("192.168.0.50", "255.255.255.0", "").is_empty());
        for (ip, mask, gw) in [
            ("0.0.0.0", "255.255.255.0", ""),
            ("127.0.0.1", "255.0.0.0", ""),
            ("224.0.0.1", "255.255.255.0", ""),
            ("192.168.0.0", "255.255.255.0", ""),
            ("192.168.0.255", "255.255.255.0", ""),
            ("192.168.0.50", "255.255.255.0", "192.168.0.50"),
            ("192.168.0.50", "255.255.255.0", "192.168.1.1"),
            ("192.168.0.50", "255.255.255.0", "192.168.0.255"),
        ] {
            assert_eq!(errs(ip, mask, gw).len(), 1, "{ip} {mask} {gw}");
        }
        // /31, /32는 허용
        assert!(errs("10.0.0.0", "255.255.255.254", "10.0.0.1").is_empty());
        assert!(errs("10.0.0.5", "255.255.255.255", "10.0.0.1").is_empty());
    }

    #[test]
    fn pending_routes_keep_old_record_until_done() {
        let old = static_profile();
        let mut new = static_profile();
        new.routes[0].dest = "10.20.0.0".into();
        let mut cfg = Config::default();
        cfg.record_applied(&old);
        cfg.record_pending(&new);
        cfg.record_pending(&new);
        assert_eq!(cfg.applied_routes.len(), 2);
        cfg.record_applied(&new);
        assert_eq!(cfg.applied_routes.len(), 1);
        assert_eq!(cfg.applied_routes[0].route, new.routes[0]);
    }

    #[test]
    fn write_atomic_replaces_and_keeps_original_on_failure() {
        let dir = std::env::temp_dir().join(format!("ip-changer-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles");
        write_atomic(&path, "처음").unwrap();
        write_atomic(&path, "다음").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "다음");
        // 다른 프로그램이 파일을 잡고 있어 교체하지 못하면 원본은 그대로, 임시 파일은 정리
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
            assert!(write_atomic(&path, "실패").is_err());
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "다음");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_aside_keeps_every_backup() {
        let dir = std::env::temp_dir().join(format!("ip-changer-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles.toml");
        assert_eq!(set_aside(&path).unwrap(), None);
        for (text, name) in [("첫째", "profiles.toml.bak"), ("둘째", "profiles.toml.bak2")] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(set_aside(&path).unwrap(), Some(dir.join(name)));
            assert!(!path.exists());
        }
        assert_eq!(std::fs::read_to_string(dir.join("profiles.toml.bak")).unwrap(), "첫째");
        assert_eq!(std::fs::read_to_string(dir.join("profiles.toml.bak2")).unwrap(), "둘째");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn static_commands() {
        let c = static_profile().netsh_commands();
        assert_eq!(c.len(), 3);
        assert_eq!(
            c[0].join(" "),
            "interface ipv4 set address name=이더넷 2 source=static address=192.168.0.50 mask=255.255.255.0 gateway=192.168.0.1"
        );
        assert_eq!(
            c[1].join(" "),
            "interface ipv4 set dnsservers name=이더넷 2 source=static address=8.8.8.8 register=primary validate=no"
        );
        assert_eq!(
            c[2].join(" "),
            "interface ipv4 add dnsservers name=이더넷 2 address=1.1.1.1 index=2 validate=no"
        );
    }

    #[test]
    fn static_without_gateway_and_dns() {
        let mut p = static_profile();
        p.gateway.clear();
        p.dns1.clear();
        p.dns2.clear();
        let c = p.netsh_commands();
        assert_eq!(c.len(), 2);
        assert!(c[0].contains(&"gateway=none".to_string()));
        assert!(c[1].contains(&"address=none".to_string()));
    }

    #[test]
    fn dhcp_commands() {
        let p = Profile { name: "집".into(), interface: "Wi-Fi".into(), dhcp: true, ..Default::default() };
        let c = p.netsh_commands();
        assert_eq!(c[0].join(" "), "interface ipv4 set address name=Wi-Fi source=dhcp");
        assert_eq!(c[1].join(" "), "interface ipv4 set dnsservers name=Wi-Fi source=dhcp");
        assert!(p.validate().is_empty());
    }

    #[test]
    fn validation() {
        assert!(static_profile().validate().is_empty());
        let mut p = static_profile();
        p.ip = "192.168.0.300".into();
        p.mask = "255.0.255.0".into();
        p.dns1.clear();
        assert_eq!(p.validate().len(), 3);
    }

    #[test]
    fn reads_old_profiles_without_routes() {
        // 라우트 기능 이전에 저장된 형식
        let old = r#"
[[profiles]]
name = "회사"
interface = "eth0"
dhcp = false
ip = "192.168.10.20"
mask = "255.255.255.0"
gateway = "192.168.10.1"
dns1 = "1.1.1.1"
dns2 = ""

[[profiles]]
name = "집"
interface = "Wi-Fi"
dhcp = true
"#;
        let cfg = Config::parse(old).unwrap();
        assert_eq!(cfg.profiles.len(), 2);
        assert!(cfg.applied_routes.is_empty());
        // BOM이 붙은 파일도 읽힘
        let with_bom = format!("\u{feff}{old}");
        assert_eq!(Config::parse(&with_bom).unwrap().profiles.len(), 2);
        assert!(cfg.profiles[0].routes.is_empty());
        assert!(cfg.profiles[1].dhcp);
        assert!(cfg.profiles.iter().all(|p| p.validate().is_empty()));
    }

    #[test]
    fn toml_roundtrip() {
        let mut cfg =
            Config { last_interface: "이더넷 2".into(), profiles: vec![static_profile()], ..Default::default() };
        cfg.record_applied(&static_profile());
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.profiles[0], cfg.profiles[0]);
        assert_eq!(back.last_interface, "이더넷 2");
        assert_eq!(back.applied_routes, cfg.applied_routes);
    }
}
