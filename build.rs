fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-env-changed=IPCHANGER_NO_ADMIN");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // 아이콘 + 버전 정보 리소스
    embed_resource::compile("assets/app.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("리소스(assets/app.rc) 컴파일 실패");

    let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("app.manifest");
    // 매니페스트(공용 컨트롤 v6 + Per-Monitor V2)를 exe에 포함
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    // 화면 테스트용: IPCHANGER_NO_ADMIN=1 이면 관리자 권한 요구 생략
    if std::env::var("IPCHANGER_NO_ADMIN").is_ok() {
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker'");
    } else {
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator'");
    }
}
