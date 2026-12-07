fn main() {
    // 图标更新后需重跑构建脚本，否则 Cargo 复用旧的嵌入资源
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
