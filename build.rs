use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn system_has_libxdo() -> bool {
    let search_dirs = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/local/lib",
        "/lib",
        "/lib64",
    ];
    search_dirs.iter().any(|dir| {
        let p = Path::new(dir);
        p.join("libxdo.so").exists() || p.join("libxdo.a").exists()
    })
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") && !system_has_libxdo() {
        // `muda` links `-lxdo` for optional native menubar edit items (unused here since `.with_menu(None)`
        // and TinyASR uses pure-Rust `x11rb` XTest directly). Provide a fallback static archive when
        // `xdotool`/`libxdo` is not installed on the host Linux system.
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let c_file = out_dir.join("xdo_fallback_stub.c");
        let o_file = out_dir.join("xdo_fallback_stub.o");
        let a_file = out_dir.join("libxdo.a");

        let stub_src = r#"
            #include <stddef.h>
            #include <stdint.h>
            void *xdo_new(const char *display) { (void)display; return NULL; }
            void xdo_free(void *xdo) { (void)xdo; }
            int xdo_move_mouse(const void *xdo, int x, int y, int screen) { (void)xdo; (void)x; (void)y; (void)screen; return 1; }
            int xdo_move_mouse_relative(const void *xdo, int x, int y) { (void)xdo; (void)x; (void)y; return 1; }
            int xdo_click_window(const void *xdo, unsigned long w, int b) { (void)xdo; (void)w; (void)b; return 1; }
            int xdo_mouse_down(const void *xdo, unsigned long w, int b) { (void)xdo; (void)w; (void)b; return 1; }
            int xdo_mouse_up(const void *xdo, unsigned long w, int b) { (void)xdo; (void)w; (void)b; return 1; }
            int xdo_enter_text_window(const void *xdo, unsigned long w, const char *s, uint32_t d) { (void)xdo; (void)w; (void)s; (void)d; return 1; }
            int xdo_send_keysequence_window(const void *xdo, unsigned long w, const char *s, uint32_t d) { (void)xdo; (void)w; (void)s; (void)d; return 1; }
            int xdo_send_keysequence_window_up(const void *xdo, unsigned long w, const char *s, uint32_t d) { (void)xdo; (void)w; (void)s; (void)d; return 1; }
            int xdo_send_keysequence_window_down(const void *xdo, unsigned long w, const char *s, uint32_t d) { (void)xdo; (void)w; (void)s; (void)d; return 1; }
        "#;

        fs::write(&c_file, stub_src).expect("write xdo_fallback_stub.c");
        let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
        let status = Command::new(&cc)
            .args(["-O2", "-fPIC", "-c"])
            .arg(&c_file)
            .arg("-o")
            .arg(&o_file)
            .status()
            .expect("invoke C compiler for libxdo fallback stub");
        assert!(status.success(), "failed compiling xdo_fallback_stub.c");

        let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());
        let status = Command::new(&ar)
            .arg("rcs")
            .arg(&a_file)
            .arg(&o_file)
            .status()
            .expect("invoke ar for libxdo.a");
        assert!(status.success(), "failed archiving libxdo.a");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
    }
}
