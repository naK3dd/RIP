fn main() {
    #[cfg(target_os = "windows")]
    embed_windows_resources();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    use std::path::Path;

    let res_dir = Path::new("../../assets/windows");
    let rc_file = res_dir.join("rip.rc");
    let ico_file = res_dir.join("rip.ico");

    println!("cargo:rerun-if-changed={}", rc_file.display());
    println!("cargo:rerun-if-changed={}", ico_file.display());

    embed_resource::compile(&rc_file, embed_resource::ParamsIncludeDirs([res_dir]))
        .manifest_optional()
        .expect("failed to compile Windows resources (rip.rc)");
}
