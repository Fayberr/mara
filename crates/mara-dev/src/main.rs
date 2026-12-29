//! `mara-dev`: hot-restart live reload supervisor for Mara applications.

mod build;
mod changes;
mod json;
mod supervisor;

fn main() {
    let args = std::env::args().skip(1);
    let config = match build::RunConfig::parse(args) {
        Ok(Some(config)) => config,
        Ok(None) => {
            print!("{}", build::USAGE);
            return;
        }
        Err(err) => {
            eprintln!("mara-dev: {err}");
            std::process::exit(2);
        }
    };
    match supervisor::run(config) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("mara-dev: {err}");
            std::process::exit(1);
        }
    }
}
