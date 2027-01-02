//! The pipe between ArrOne and its elevated broker.
//!
//! ArrOne creates the pipe, starts the broker with "runas", and talks only to
//! that process. The broker answers only the ArrOne programs in its own folder.

use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::core::GUID;
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_CANCELLED, ERROR_PIPE_CONNECTED,
        INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::{
        Com::CoTaskMemFree,
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
            GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS,
        },
        Threading::{
            GetProcessId, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
            CREATE_NO_WINDOW, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        Shell::{
            FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_System, SHGetKnownFolderPath,
            ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_HIDE,
    },
};

const BROKER: &str = "arrone-broker.exe";
const CLIENTS: [&str; 2] = ["arrone.exe", "arrone-cli.exe"];
const LIMIT: u64 = 64 * 1024;
/// Lets the pipe's other end learn who we are, never act as us.
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn last_error(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

fn own_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.parent().ok_or("no program folder")?.to_path_buf())
}

fn read_line(pipe: &File) -> Result<Vec<u8>, String> {
    let mut line = Vec::new();
    BufReader::new(pipe.take(LIMIT))
        .read_until(b'\n', &mut line)
        .map_err(|e| e.to_string())?;
    if line.pop() != Some(b'\n') {
        return Err("the other side closed the pipe".into());
    }
    Ok(line)
}

fn write_line(mut pipe: &File, line: &[u8]) -> Result<(), String> {
    pipe.write_all(&[line, b"\n"].concat())
        .map_err(|e| e.to_string())
}

/// Only the current user and administrators may open it, and the name must be new.
fn create_pipe(path: &str) -> Result<File, String> {
    let sddl = wide("D:P(A;;GA;;;OW)(A;;GA;;;BA)");
    let mut descriptor = null_mut();
    // SAFETY: `sddl` is NUL terminated; `descriptor` receives a LocalAlloc'd block.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if converted == 0 {
        return Err(last_error("pipe permissions"));
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: the name and attributes live across the call.
    let handle = unsafe {
        CreateNamedPipeW(
            wide(path).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            LIMIT as u32,
            LIMIT as u32,
            0,
            &attributes,
        )
    };
    let failed = (handle == INVALID_HANDLE_VALUE).then(|| last_error("create pipe"));
    // SAFETY: allocated by the conversion above and no longer used.
    unsafe { LocalFree(descriptor) };
    match failed {
        Some(e) => Err(e),
        // SAFETY: a new handle that only this `File` owns.
        None => Ok(unsafe { File::from_raw_handle(handle) }),
    }
}

/// Starts the broker elevated, sends one request and returns its reply.
/// Blocks while the UAC prompt is open.
pub fn ask_broker(request: &[u8]) -> Result<Vec<u8>, String> {
    let broker = own_folder()?.join(BROKER);
    // Windows would report a missing file as if the user had declined the prompt.
    if !broker.is_file() {
        return Err(format!("{} is missing", broker.display()));
    }
    let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let name = format!("arrone-{}-{nanos}", std::process::id());
    let path = format!(r"\\.\pipe\{name}");
    let pipe = create_pipe(&path)?;

    let (verb, file, args) = (wide("runas"), wide(&broker), wide(&name));
    // SAFETY: an all-zero SHELLEXECUTEINFOW is valid.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: the strings outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        // SAFETY: reads the calling thread's error code.
        return Err(match unsafe { GetLastError() } {
            ERROR_CANCELLED => "administrator rights were not given".into(),
            _ => last_error("start the broker"),
        });
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS gave us this process handle.
    let broker_pid = unsafe { GetProcessId(info.hProcess) };

    // If the broker dies first, connect ourselves so the wait below ends.
    let process = info.hProcess as usize;
    let unblock = path.clone();
    std::thread::spawn(move || {
        // SAFETY: the thread owns the handle and closes it once.
        unsafe {
            WaitForSingleObject(process as _, INFINITE);
            CloseHandle(process as _);
        }
        let _ = OpenOptions::new().read(true).write(true).open(unblock);
    });

    let handle = pipe.as_raw_handle() as _;
    // SAFETY: `handle` is our pipe, used synchronously.
    let connected = unsafe {
        ConnectNamedPipe(handle, null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED
    };
    let mut pid = 0;
    // SAFETY: `handle` is valid and `pid` is writable.
    let known = unsafe { GetNamedPipeClientProcessId(handle, &mut pid) } != 0;
    if !connected || !known || pid != broker_pid {
        return Err("the broker did not answer".into());
    }
    write_line(&pipe, request)?;
    read_line(&pipe)
}

fn image_of(pid: u32) -> Result<PathBuf, String> {
    // SAFETY: the handle is checked and closed; the buffer length is passed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(last_error("open the caller"));
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return Err("cannot identify the caller".into());
        }
        Ok(std::ffi::OsString::from_wide(&buf[..len as usize]).into())
    }
}

/// The broker side: connect, check who is asking, answer once.
pub fn serve_one(name: &str, answer: impl FnOnce(&[u8]) -> Vec<u8>) -> Result<(), String> {
    if !name.starts_with("arrone-") || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("bad pipe name".into());
    }
    let pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(format!(r"\\.\pipe\{name}"))
        .map_err(|e| e.to_string())?;
    let mut pid = 0;
    // SAFETY: `pipe` is open and `pid` is writable.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as _, &mut pid) } == 0 {
        return Err(last_error("identify the caller"));
    }
    let caller = image_of(pid)?;
    let folder = own_folder()?;
    if !CLIENTS.iter().any(|c| {
        caller
            .as_os_str()
            .eq_ignore_ascii_case(folder.join(c).as_os_str())
    }) {
        return Err("the caller is not ArrOne".into());
    }
    let request = read_line(&pipe)?;
    write_line(&pipe, &answer(&request))
}

/// From Windows itself: an elevated process must not trust `%ProgramData%`.
pub fn program_data() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_ProgramData)
}

/// Stops the service if it runs, then starts it. Only the broker, which gets
/// `name` from a fixed list, should call this.
pub fn restart_service(name: &str) -> Result<(), String> {
    let net = known_folder(&FOLDERID_System)?.join("net.exe");
    let run = |verb| {
        std::process::Command::new(&net)
            .args([verb, name])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("cannot run net.exe: {e}"))
    };
    // A service that is still starting (an installer starts it) refuses both
    // verbs for a while, so try again. A failed stop alone means it is stopped.
    for attempt in 0..15 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        run("stop")?;
        if run("start")?.success() {
            return Ok(());
        }
    }
    Err(format!("Windows could not start the {name} service"))
}

/// Lets the LocalService account, which the app services run as, change `dir`.
/// `/L` keeps a link planted there from redirecting the grant.
pub fn grant_local_service(dir: &std::path::Path) -> Result<(), String> {
    let icacls = known_folder(&FOLDERID_System)?.join("icacls.exe");
    let status = std::process::Command::new(icacls)
        .arg(dir)
        .args(["/grant", "*S-1-5-19:(OI)(CI)M", "/L", "/Q"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("cannot run icacls.exe: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cannot give the service access to {}", dir.display()))
}

/// Leaves `dir` and what is in it to SYSTEM and administrators.
pub fn restrict_to_admins(dir: &std::path::Path) -> Result<(), String> {
    let icacls = known_folder(&FOLDERID_System)?.join("icacls.exe");
    let status = std::process::Command::new(icacls)
        .arg(dir)
        .args(["/inheritance:r", "/grant:r"])
        .args(["*S-1-5-32-544:(OI)(CI)F", "*S-1-5-18:(OI)(CI)F", "/L", "/Q"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("cannot run icacls.exe: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cannot protect {}", dir.display()))
}

/// Unpacks one named file of a zip into `to`, with Windows' own `tar.exe`.
pub fn unzip(zip: &std::path::Path, to: &std::path::Path, file: &str) -> Result<(), String> {
    let tar = known_folder(&FOLDERID_System)?.join("tar.exe");
    let status = std::process::Command::new(tar)
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(to)
        .arg(file)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("cannot run tar.exe: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("cannot unpack {file}"))
}

pub fn program_files() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_ProgramFiles)
}

fn known_folder(id: &GUID) -> Result<PathBuf, String> {
    let mut raw = null_mut();
    // SAFETY: `raw` receives a string that is freed below, also on failure.
    unsafe {
        let status = SHGetKnownFolderPath(id, 0, null_mut(), &mut raw);
        let path = (status == 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, len))
        });
        CoTaskMemFree(raw as _);
        path.map(PathBuf::from)
            .ok_or_else(|| "cannot find a Windows folder".into())
    }
}
