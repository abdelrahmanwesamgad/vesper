//! Installed on Windows as vesper.com beside Vesper.exe. cmd and PowerShell neither wait for a program with windows nor get
//! its output; `vesper` finds a .com before an .exe, and this one waits and hands on its own input, output and exit code.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match run() {
        // every code Vesper ends with is small
        Ok(code) => std::process::ExitCode::from(code.unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("Could not start Vesper: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run() -> std::io::Result<Option<i32>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::{Command, Stdio};
    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    let mut vesper = Command::new(std::env::current_exe()?.with_file_name("Vesper.exe"));
    vesper.args(std::env::args_os().skip(1));
    // the app itself: it goes its own way, holding nothing of ours, and nobody waits for it
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    // Vesper.exe gets copies; these must not travel on to what it starts, or the caller never sees the end of the output
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if let Ok(h) = unsafe { GetStdHandle(which) } {
            let _ = unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
        }
    }
    if words.is_empty() || words == ["listen"] {
        vesper.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        return Ok(Some(0));
    }
    // Ctrl+C, or whoever ends this program, ends Vesper.exe too, and that hangs up. An app it has started is not in the job.
    let job = unsafe { CreateJobObjectW(None, None) }?;
    let _closes = unsafe { OwnedHandle::from_raw_handle(job.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    unsafe { SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32) }?;
    let mut child = vesper.spawn()?;
    unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) }?;
    Ok(child.wait()?.code())
}

#[cfg(not(windows))]
fn main() {}
