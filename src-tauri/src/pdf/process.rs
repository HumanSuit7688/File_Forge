use crate::domain::Problem;
use crate::process::{self, Limits};
use std::ffi::OsString;
use std::path::Path;

pub fn run(
    exe: &Path,
    args: &[OsString],
    cancelled: &dyn Fn() -> bool,
) -> Result<(i32, String), Problem> {
    process::run(
        exe,
        args,
        &Limits {
            name: "qpdf",
            seconds: 30,
            processes: 1,
            memory_mib: 768,
        },
        cancelled,
    )
}
