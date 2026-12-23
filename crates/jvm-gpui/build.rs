use std::path::Path;

fn main() {
    // 图标更新后需重跑构建脚本，否则 Cargo 复用旧的嵌入资源
    println!("cargo:rerun-if-changed=resources/jvm.rc");
    println!("cargo:rerun-if-changed=resources/icon.ico");
    let dir = Path::new("resources");
    #[cfg(windows)]
    embed_resource::compile(dir.join("jvm.rc"), embed_resource::ParamsIncludeDirs([dir]))
        .manifest_optional()
        .unwrap();
}
