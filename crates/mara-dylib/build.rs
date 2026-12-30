//! Says why a build fails before rustc does: a release build with `panic = "abort"`
//! stops in this library with a message about panic runtimes.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    let abort = std::env::var("CARGO_CFG_PANIC").is_ok_and(|p| p == "abort");
    if release || abort {
        println!(
            "cargo::error=the `dynamic` feature of `mara` is for debug builds, leave it out of release builds and of profiles with `panic = \"abort\"`"
        );
    }
}
