use crate::profile::ApplyPlan;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winsafe::{self as w, co};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq)]
pub struct AdapterInfo {
    pub name: String,
    pub description: String,
    pub up: bool,
    pub ipv4: Vec<String>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
}

/// 현재 PC의 네트워크 어댑터 목록(루프백 제외)
pub fn list_adapters() -> Result<Vec<AdapterInfo>, String> {
    let adapters = ipconfig::get_adapters().map_err(|e| format!("어댑터 목록 조회 실패: {e}"))?;
    let v4 = |a: &[std::net::IpAddr]| -> Vec<String> {
        a.iter().filter(|ip| ip.is_ipv4()).map(|ip| ip.to_string()).collect()
    };
    let mut list: Vec<AdapterInfo> = adapters
        .iter()
        .filter(|a| a.if_type() != ipconfig::IfType::SoftwareLoopback)
        .map(|a| {
            // 각 IPv4 주소가 속한 네트워크 prefix를 찾아 "/길이" 표시
            let ipv4 = a
                .ip_addresses()
                .iter()
                .filter_map(|ip| match ip {
                    std::net::IpAddr::V4(v) => Some(*v),
                    _ => None,
                })
                .map(|v| {
                    let len = a
                        .prefixes()
                        .iter()
                        .filter_map(|(net, len)| match net {
                            std::net::IpAddr::V4(n) if *len > 0 && *len < 32 => {
                                let mask = u32::MAX << (32 - len);
                                (u32::from(*n) == u32::from(v) & mask).then_some(*len)
                            }
                            _ => None,
                        })
                        .max();
                    match len {
                        Some(l) => format!("{v}/{l}"),
                        None => v.to_string(),
                    }
                })
                .collect::<Vec<_>>();
            AdapterInfo {
                name: a.friendly_name().to_string(),
                description: a.description().to_string(),
                up: a.oper_status() == ipconfig::OperStatus::IfOperStatusUp,
                ipv4,
                gateways: v4(a.gateways()),
                dns: v4(a.dns_servers()),
            }
        })
        .collect();
    list.sort_by(|a, b| b.up.cmp(&a.up).then(a.name.cmp(&b.name)));
    Ok(list)
}

/// 어댑터 상태를 `interval`마다 확인해서 달라졌을 때만 `on_change`를 부른다(끝나지 않음, 작업 스레드용).
/// Windows에는 DNS 변경까지 알려주는 통지가 없어서 주기적으로 비교한다.
pub fn watch(interval: std::time::Duration, on_change: impl Fn(Vec<AdapterInfo>)) {
    let mut last: Option<Vec<AdapterInfo>> = None;
    loop {
        std::thread::sleep(interval);
        // 일시적인 조회 실패는 무시하고 다음 주기에 다시 확인
        let Ok(list) = list_adapters() else { continue };
        if last.as_ref() != Some(&list) {
            last = Some(list.clone());
            on_change(list);
        }
    }
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // 콘솔 출력은 Windows 언어마다 다른 문자 집합(한국어는 CP949)
        Err(_) => w::MultiByteToWideChar(co::CP::OEMCP, co::MBC::NoValue, bytes)
            .map(|v| String::from_utf16_lossy(&v))
            .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// 표시 순서로 정렬·필터:
/// 1) 마지막으로 선택한 인터페이스, 2) `pinned`(예: 편집 중인 프로필의 인터페이스), 3) 연결된 인터페이스,
/// 4) `show_all`일 때만 나머지(끊김·가상). 연결된 게 하나도 없으면 전부 보여준다.
pub fn ordered<'a>(adapters: &'a [AdapterInfo], last: &str, pinned: &str, show_all: bool) -> Vec<&'a AdapterInfo> {
    let rank = |a: &AdapterInfo| -> u8 {
        if !last.is_empty() && a.name == last {
            0
        } else if !pinned.is_empty() && a.name == pinned {
            1
        } else if a.up {
            2
        } else {
            3
        }
    };
    let any_selectable = adapters.iter().any(|a| rank(a) < 3);
    let mut list: Vec<&AdapterInfo> = adapters
        .iter()
        .filter(|a| show_all || !any_selectable || rank(a) < 3)
        .collect();
    list.sort_by_key(|a| rank(a)); // stable: 같은 그룹은 기존(이름) 순서 유지
    list
}

/// 인터페이스가 이미 DHCP로 설정돼 있는지. netsh 오류 문구는 Windows 언어마다 달라서 설정값을 직접 읽는다.
fn dhcp_enabled(iface: &str) -> bool {
    let Ok(adapters) = ipconfig::get_adapters() else { return false };
    let Some(a) = adapters.iter().find(|a| a.friendly_name() == iface) else { return false };
    let key = format!(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{}", a.adapter_name());
    matches!(
        w::HKEY::LOCAL_MACHINE.RegGetValue(Some(&key), Some("EnableDHCP"), co::RRF::RT_REG_DWORD),
        Ok(w::RegistryValue::Dword(1))
    )
}

/// 주소를 DHCP로 바꾸는 명령이면 대상 인터페이스 이름
fn dhcp_address_target(args: &[String]) -> Option<&str> {
    if args.iter().any(|a| a == "address") && args.iter().any(|a| a == "source=dhcp") {
        args.iter().find_map(|a| a.strip_prefix("name="))
    } else {
        None
    }
}

/// netsh 전체 경로. 이름만 쓰면 exe와 같은 폴더의 가짜 netsh.exe가 관리자 권한으로 실행될 수 있다.
/// (환경 변수는 사용자가 바꿀 수 있으므로 Windows API로 시스템 폴더를 얻음)
fn netsh_path() -> Result<std::path::PathBuf, String> {
    let dir = w::GetSystemDirectory().map_err(|e| format!("시스템 폴더 확인 실패: {e}"))?;
    Ok(std::path::Path::new(&dir).join("netsh.exe"))
}

/// netsh 한 번 실행
fn netsh(args: &[String]) -> Result<(), String> {
    let out = Command::new(netsh_path()?)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("netsh 실행 실패: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let stdout = decode(&out.stdout).trim().to_string();
    let stderr = decode(&out.stderr).trim().to_string();
    let msg = if !stdout.is_empty() { stdout } else { stderr };
    Err(format!("netsh {}\n→ {}", args.join(" "), msg))
}

/// 적용 결과. 주소 설정에는 성공했고, `errors`에는 그 뒤에 실패한 항목이 담긴다.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    /// 추가한 라우트 수
    pub routes: usize,
    pub errors: Vec<String>,
}

/// 적용 계획 실행. Err면 주소를 바꾸지 못한 것이고, 지웠던 임시 라우트는 되살려 둔다.
pub fn execute(plan: &ApplyPlan) -> Result<Applied, String> {
    // 라우트가 여러 개 실패해도 오래 걸리지 않게 재시도 시간은 모두 합쳐 10초
    run_plan(plan, std::time::Duration::from_secs(10), &mut |c| match netsh(c) {
        // 이미 DHCP면 netsh가 실패로 끝나지만 원하는 상태이므로 성공으로 본다
        Err(_) if dhcp_address_target(c).is_some_and(dhcp_enabled) => Ok(()),
        r => r,
    })
}

fn run_plan(
    plan: &ApplyPlan,
    retry_for: std::time::Duration,
    run: &mut dyn FnMut(&[String]) -> Result<(), String>,
) -> Result<Applied, String> {
    // 1) 다른 프로필의 임시 라우트 정리(없으면 오류 나므로 무시)
    let removed: Vec<_> = plan.cleanup.iter().filter(|(del, _)| run(del).is_ok()).collect();
    // 2) IP/DNS. 주소를 바꾸지 못하면 멈추고, DNS만 실패하면 나머지는 계속
    let mut done = Applied::default();
    for (i, c) in plan.main.iter().enumerate() {
        if let Err(e) = run(c) {
            if i == 0 {
                for (_, add) in removed {
                    let _ = run(add);
                }
                return Err(e);
            }
            done.errors.push(format!("DNS 설정 실패\n{e}"));
        }
    }
    // 3) 임시 라우트: 기존 것 삭제 후 추가. 주소 적용 직후(특히 DHCP)엔
    //    게이트웨이에 아직 닿지 않아 실패할 수 있으므로 잠시 재시도
    let deadline = std::time::Instant::now() + retry_for;
    for (del, add) in &plan.routes {
        let _ = run(del);
        loop {
            match run(add) {
                Ok(()) => {
                    done.routes += 1;
                    break;
                }
                Err(e) if std::time::Instant::now() >= deadline => {
                    done.errors.push(format!("라우트 추가 실패\n{e}"));
                    break;
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
            }
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dhcp_target_only_for_dhcp_address_command() {
        use crate::profile::Profile;
        let p = Profile { interface: "이더넷 2".into(), dhcp: true, ..Default::default() };
        let c = p.netsh_commands();
        assert_eq!(dhcp_address_target(&c[0]), Some("이더넷 2"));
        assert_eq!(dhcp_address_target(&c[1]), None); // DNS 명령
        let fixed = Profile { dhcp: false, ip: "10.0.0.2".into(), ..p };
        assert!(fixed.netsh_commands().iter().all(|c| dhcp_address_target(c).is_none()));
        for a in list_adapters().unwrap() {
            println!("{} | dhcp={}", a.name, dhcp_enabled(&a.name));
        }
        assert!(!dhcp_enabled("없는 인터페이스"));
    }

    /// 실제 netsh 대신 `fail`에 든 말이 있는 명령만 실패시키고, 실행한 명령을 기록한다
    fn run_fake(fail: &[&str]) -> (Result<Applied, String>, Vec<String>) {
        use crate::profile::{Profile, Route};
        let route = |dest: &str| Route { dest: dest.into(), mask: "255.255.0.0".into(), ..Default::default() };
        let old = Profile { interface: "e".into(), routes: vec![route("10.9.0.0")], ..Default::default() };
        let p = Profile {
            interface: "e".into(),
            ip: "10.0.0.2".into(),
            mask: "255.255.255.0".into(),
            dns1: "8.8.8.8".into(),
            routes: vec![route("10.1.0.0"), route("10.2.0.0")],
            ..Default::default()
        };
        let mut log = vec![];
        let r = run_plan(&p.apply_plan(&[old], &[]), std::time::Duration::ZERO, &mut |c| {
            let line = c.join(" ");
            log.push(line.clone());
            if fail.iter().any(|f| line.contains(f)) { Err(line) } else { Ok(()) }
        });
        (r, log)
    }

    #[test]
    fn plan_reports_partial_failure_and_tries_everything() {
        assert_eq!(run_fake(&[]).0, Ok(Applied { routes: 2, errors: vec![] }));
        let (r, _) = run_fake(&["dnsservers", "add route prefix=10.1"]);
        let r = r.unwrap();
        assert_eq!((r.routes, r.errors.len()), (1, 2), "DNS와 첫 라우트가 실패해도 둘째 라우트는 추가");
    }

    #[test]
    fn address_failure_restores_removed_routes() {
        let (r, log) = run_fake(&["set address"]);
        assert!(r.is_err());
        assert!(log.last().unwrap().contains("add route prefix=10.9.0.0/16"), "{log:?}");
        assert!(!log.iter().any(|l| l.contains("10.1.0.0")));
        // 원래 없던 라우트는 되살리지 않는다
        let (_, log) = run_fake(&["set address", "delete route"]);
        assert!(!log.iter().any(|l| l.contains("add route")), "{log:?}");
    }

    #[test]
    fn decodes_console_output() {
        assert_eq!(decode("요소가 없습니다.".as_bytes()), "요소가 없습니다.");
        // OEM 문자 집합이 무엇이든 ASCII 부분은 남고 실패하지 않는다
        assert!(decode(&[b'a', 0xb0, 0xa1, b'z']).starts_with('a'));
    }

    fn ad(name: &str, up: bool) -> AdapterInfo {
        AdapterInfo { name: name.into(), description: String::new(), up, ipv4: vec![], gateways: vec![], dns: vec![] }
    }

    #[test]
    fn ordering_and_filter() {
        let list = vec![ad("eth0", true), ad("Bluetooth", false), ad("Wi-Fi", true), ad("이더넷 2", false)];
        let names = |v: Vec<&AdapterInfo>| v.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        // 기본: 연결된 것만
        assert_eq!(names(ordered(&list, "", "", false)), ["eth0", "Wi-Fi"]);
        // 마지막 선택(끊겨 있어도) 맨 앞
        assert_eq!(names(ordered(&list, "이더넷 2", "", false)), ["이더넷 2", "eth0", "Wi-Fi"]);
        assert_eq!(names(ordered(&list, "Wi-Fi", "", false)), ["Wi-Fi", "eth0"]);
        // 편집 중인 프로필 인터페이스도 포함
        assert_eq!(names(ordered(&list, "Wi-Fi", "Bluetooth", false)), ["Wi-Fi", "Bluetooth", "eth0"]);
        // 모두 표시
        assert_eq!(names(ordered(&list, "Wi-Fi", "", true)), ["Wi-Fi", "eth0", "Bluetooth", "이더넷 2"]);
        // 연결된 게 없으면 전부
        let down = vec![ad("a", false), ad("b", false)];
        assert_eq!(ordered(&down, "", "", false).len(), 2);
    }

    #[test]
    fn netsh_uses_full_path() {
        let p = netsh_path().unwrap();
        assert!(p.is_absolute() && p.is_file(), "{}", p.display());
    }

    #[test]
    fn adapters_listed() {
        let list = super::list_adapters().unwrap();
        for a in &list {
            println!("{} | up={} | {:?} | gw {:?} | dns {:?}", a.name, a.up, a.ipv4, a.gateways, a.dns);
        }
        assert!(!list.is_empty());
    }
}
