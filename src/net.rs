use crate::profile::ApplyPlan;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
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

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // 한국어 Windows 콘솔 출력(CP949)
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn adapters_listed() {
        let list = super::list_adapters().unwrap();
        for a in &list {
            println!("{} | up={} | {:?} | gw {:?} | dns {:?}", a.name, a.up, a.ipv4, a.gateways, a.dns);
        }
        assert!(!list.is_empty());
    }
}

/// netsh 한 번 실행
fn netsh(args: &[String]) -> Result<(), String> {
    let out = Command::new("netsh")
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

/// 적용 계획 실행. 성공 시 추가한 라우트 수를 돌려줌.
pub fn execute(plan: &ApplyPlan) -> Result<usize, String> {
    // 1) 다른 프로필의 임시 라우트 정리(없으면 오류 나므로 무시)
    for c in &plan.cleanup {
        let _ = netsh(c);
    }
    // 2) IP/DNS
    for c in &plan.main {
        netsh(c)?;
    }
    // 3) 임시 라우트: 기존 것 삭제 후 추가. 주소 적용 직후(특히 DHCP)엔
    //    게이트웨이에 아직 닿지 않아 실패할 수 있으므로 최대 10초 재시도
    for (del, add) in &plan.routes {
        let _ = netsh(del);
        let mut last = Ok(());
        for attempt in 0..10 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            last = netsh(add);
            if last.is_ok() {
                break;
            }
        }
        last.map_err(|e| format!("IP 설정은 적용됐지만 라우트 추가에 실패했습니다.\n{e}"))?;
    }
    Ok(plan.routes.len())
}
