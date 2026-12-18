//! Embed the application icon + version resource into qingdu.exe on Windows so
//! Explorer, shortcuts and the taskbar show the QingDu icon instead of the
//! generic executable icon. Works with both MSVC (rc.exe) and GNU (windres).

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/qingdu.rc");
        println!("cargo:rerun-if-changed=assets/qingdu.ico");
        let _ = embed_resource::compile("assets/qingdu.rc", embed_resource::NONE);
    }
}
