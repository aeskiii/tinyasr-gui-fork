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

fn collect_webview2_dlls(dir: &Path, arch: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path.file_name().is_some_and(|name| name == "out") {
            let dll = path.join(arch).join("WebView2Loader.dll");
            if dll.is_file() {
                out.push(dll);
            }
        } else {
            collect_webview2_dlls(&path, arch, depth - 1, out);
        }
    }
}

fn webview2_dll_candidates(profile_dir: &Path, arch: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    // Normal case: `webview2-com-sys` has already copied the loader into its OUT_DIR.
    let build_dir = profile_dir.join("build");
    if let Ok(entries) = fs::read_dir(&build_dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("webview2-com-sys")
            {
                collect_webview2_dlls(&entry.path(), arch, 4, &mut candidates);
            }
        }
    }

    // Fallback for clean builds where the dependency's build script has not run yet.
    if candidates.is_empty() {
        let cargo_home = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE")
                    .or_else(|| env::var_os("HOME"))
                    .map(|home| PathBuf::from(home).join(".cargo"))
            });
        if let Some(cargo_home) = cargo_home {
            let registry_src = cargo_home.join("registry").join("src");
            if let Ok(registries) = fs::read_dir(&registry_src) {
                for registry in registries.flatten() {
                    let Ok(crates) = fs::read_dir(registry.path()) else {
                        continue;
                    };
                    for krate in crates.flatten() {
                        if krate
                            .file_name()
                            .to_string_lossy()
                            .starts_with("webview2-com-sys-")
                        {
                            let dll = krate.path().join(arch).join("WebView2Loader.dll");
                            if dll.is_file() {
                                candidates.push(dll);
                            }
                        }
                    }
                }
            }
        }
    }

    candidates.sort_by_key(|path| {
        fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    });
    candidates
}

fn stage_webview2_loader() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => return,
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    // OUT_DIR is `<target>/<profile>/build/<pkg>/<hash>/out` (or the older
    // `<target>/<profile>/build/<pkg>-<hash>/out` layout); walk up to the profile dir.
    let Some(profile_dir) = out_dir
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return;
    };

    let candidates = webview2_dll_candidates(&profile_dir, arch);
    let Some(source) = candidates.last() else {
        println!(
            "cargo:warning=WebView2Loader.dll ({arch}) was not found; copy it next to the executable manually"
        );
        return;
    };

    let destination = profile_dir.join("WebView2Loader.dll");
    if let Err(err) = fs::copy(source, &destination) {
        println!(
            "cargo:warning=failed to copy WebView2Loader.dll from {} to {}: {err}",
            source.display(),
            destination.display()
        );
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    stage_webview2_loader();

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
