//! Writes Rewind's scripted week into a profile's store, through the
//! store's own writes, for the browser check:
//!
//! ```text
//! rewind-fixture --profile <folder> [--captures <folder of PNGs>]
//! ```
//!
//! The week ends now, in local time, so yesterday is the scripted day.

use std::path::PathBuf;

use jaal_ui::library_view::rewind::source::write_fixture;

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut profile, mut captures) = (None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--profile" => profile = args.next().map(PathBuf::from),
            "--captures" => captures = args.next().map(PathBuf::from),
            other => {
                eprintln!("rewind-fixture: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let Some(profile) = profile else {
        eprintln!("usage: rewind-fixture --profile <folder> [--captures <folder>]");
        std::process::exit(2);
    };
    let now = jaal_ui::library::now() * 1000;
    let offset = jaal_ui::library::local_offset();
    match write_fixture(&profile, now, offset, captures.as_deref()) {
        Ok(visits) => println!("rewind-fixture: wrote {visits} visits to {}", profile.display()),
        Err(error) => {
            eprintln!("rewind-fixture: {error}");
            std::process::exit(1);
        }
    }
}
