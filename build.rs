fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=IPCHANGER_NO_ADMIN");
    // 화면 테스트용: IPCHANGER_NO_ADMIN=1 이면 관리자 매니페스트 생략
    if std::env::var("IPCHANGER_NO_ADMIN").is_ok() {
        return;
    }
    // exe에 관리자 권한 요구 매니페스트를 포함 → 실행 시 UAC 창 표시
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator'");
}
