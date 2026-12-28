fn main() {
    // Windows defaults to a 1 MiB main-thread stack (vs. 8 MiB on macOS/Linux),
    // which can overflow in unoptimized debug builds of the multi-command CLI.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg=/STACK:8388608"),
            Ok("gnu") => println!("cargo:rustc-link-arg=-Wl,--stack,8388608"),
            _ => {}
        }
    }
}
