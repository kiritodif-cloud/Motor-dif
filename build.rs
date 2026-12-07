fn main() {
    println!("cargo:rerun-if-env-changed=MOTOR_DIF_APP_ICON");
    println!("cargo:rerun-if-env-changed=MOTOR_DIF_APP_NAME");
    #[cfg(target_os = "windows")]
    {
        let icon_env = std::env::var("MOTOR_DIF_APP_ICON").ok();
        let name_env = std::env::var("MOTOR_DIF_APP_NAME").ok();
        let has_icon = icon_env
            .as_deref()
            .map(|s| !s.trim().is_empty() && std::path::Path::new(s.trim()).exists())
            .unwrap_or(false);
        let has_name = name_env
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if has_icon || has_name {
            let mut res = winresource::WindowsResource::new();
            if has_icon {
                let p = icon_env.unwrap();
                println!("cargo:rerun-if-changed={}", p.trim());
                res.set_icon(p.trim());
            }
            if has_name {
                let n = name_env.unwrap();
                let n = n.trim();
                res.set("FileDescription", n);
                res.set("ProductName", n);
            }
            let _ = res.compile();
        }
    }
}
