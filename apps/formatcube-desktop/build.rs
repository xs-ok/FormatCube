fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    #[cfg(target_os = "windows")]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icon.ico");
        resource.set("FileDescription", "格式魔方 FormatCube");
        resource.set("ProductName", "格式魔方 FormatCube");
        resource.set("CompanyName", "FormatCube");
        resource.set("LegalCopyright", "MIT License");
        resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
        resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        resource
            .compile()
            .expect("嵌入 Windows 图标与版本资源失败");
    }
}
