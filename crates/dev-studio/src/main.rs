//! Standalone development surface for supervising Light builds.
#[cfg(not(any(target_os = "ios", target_family = "wasm")))]
mod protocol;
#[cfg(not(any(target_os = "ios", target_family = "wasm")))]
mod studio;

#[cfg(not(any(target_os = "ios", target_family = "wasm")))]
fn main() -> std::io::Result<()> {
    studio::run()
}

#[cfg(any(target_os = "ios", target_family = "wasm"))]
fn main() {
    eprintln!("light-studio requires a native terminal host.");
}
