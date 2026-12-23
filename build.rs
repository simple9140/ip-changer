fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-env-changed=IPCHANGER_NO_ADMIN");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // 버전은 Cargo.toml 한 곳에서만 관리: 리소스용 헤더를 만들어 넘김
    let env = |k: &str| std::env::var(k).unwrap();
    let out_dir = env("OUT_DIR");
    let header = format!(
        "#define APP_VERSION_NUM {},{},{},0\n#define APP_VERSION_STR \"{}\"\n",
        env("CARGO_PKG_VERSION_MAJOR"),
        env("CARGO_PKG_VERSION_MINOR"),
        env("CARGO_PKG_VERSION_PATCH"),
        env("CARGO_PKG_VERSION"),
    );
    std::fs::write(std::path::Path::new(&out_dir).join("version.h"), header).expect("version.h 생성 실패");

    // 아이콘 + 버전 정보 리소스
    embed_resource::compile("assets/app.rc", embed_resource::ParamsIncludeDirs([&out_dir]))
        .manifest_optional()
        .expect("리소스(assets/app.rc) 컴파일 실패");

    // 매니페스트(공용 컨트롤 v6 + Per-Monitor V2)를 exe에 포함
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    // 링커는 프로젝트 폴더에서 실행됨. 절대 경로에 쉼표가 있으면 옵션 구문 오류(LNK1117)가 나므로 상대 경로 사용
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:app.manifest");
    // 함께 쓰는 DLL은 System32에서만 찾는다. exe 옆에 놓인 가짜 IPHLPAPI.DLL 등이 관리자 권한으로 실행되는 것을 막음
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // 화면 테스트용: IPCHANGER_NO_ADMIN=1 이면 관리자 권한 요구 생략
    if std::env::var("IPCHANGER_NO_ADMIN").is_ok() {
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker'");
    } else {
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator'");
    }
}
