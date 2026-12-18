//! The channel between the native host and the app.
//!
//! On Windows a named pipe:
//! * Its name carries the user's SID and its DACL lets only that user (and SYSTEM) in.
//! * Remote clients are refused; the first instance is created exclusively, so another
//!   process cannot squat on the name.
//!
//! On macOS and Linux a Unix socket in a folder only the user can enter (0700), the socket
//! itself 0600; a client of another user is refused.
//!
//! Everywhere the app checks that the client is `keycove-host` next to `keycove`, and the host
//! checks that the server is that `keycove`.

use std::path::{Path, PathBuf};

#[cfg(windows)]
pub const APP_EXE: &str = "keycove.exe";
#[cfg(windows)]
pub const HOST_EXE: &str = "keycove-host.exe";
#[cfg(not(windows))]
pub const APP_EXE: &str = "keycove";
#[cfg(not(windows))]
pub const HOST_EXE: &str = "keycove-host";

/// One connection between the host and the app.
#[cfg(windows)]
pub type Stream = std::fs::File;
#[cfg(unix)]
pub type Stream = std::os::unix::net::UnixStream;

/// The sibling executable `name` in the folder of the running one.
pub fn sibling(name: &str) -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|dir| dir.join(name))
}

#[cfg_attr(not(any(windows, unix)), allow(dead_code))]
fn same_path(a: &Path, b: &Path) -> bool {
    let normalize = |path: &Path| {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let text = canonical.to_string_lossy().into_owned();
        // Windows and macOS compare paths without case; Linux does not.
        if cfg!(any(windows, target_os = "macos")) { text.to_lowercase() } else { text }
    };
    normalize(a) == normalize(b)
}

#[cfg(windows)]
mod imp {
    use keycove_i18n::{t, tr};
    use super::{APP_EXE, HOST_EXE, same_path, sibling};
    use std::fs::File;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::PathBuf;
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
        PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::{HSTRING, PWSTR};

    fn error(message: impl Into<String>) -> std::io::Error {
        std::io::Error::other(message.into())
    }

    /// The current user's SID in string form (`S-1-5-21-…`).
    pub fn user_sid() -> std::io::Result<String> {
        // SAFETY: the token handle is closed; buffers are sized from the first call.
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(|e| error(e.message()))?;
            let mut needed = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
            let mut buffer = vec![0u8; needed as usize];
            let result = GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                needed,
                &mut needed,
            );
            let _ = CloseHandle(token);
            result.map_err(|e| error(e.message()))?;
            let user = &*(buffer.as_ptr() as *const TOKEN_USER);
            let mut text = PWSTR::null();
            ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(|e| error(e.message()))?;
            let sid = text.to_string().map_err(|_| error(t("Invalid SID")));
            let _ = LocalFree(HLOCAL(text.0.cast()));
            sid
        }
    }

    pub fn pipe_name() -> std::io::Result<String> {
        Ok(format!(r"\\.\pipe\keycove-bridge-{}", user_sid()?))
    }

    fn process_path(pid: u32) -> std::io::Result<PathBuf> {
        // SAFETY: the process handle is closed; the buffer length is passed in and updated.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| error(e.message()))?;
            let mut buffer = vec![0u16; 32_768];
            let mut length = buffer.len() as u32;
            let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
            let _ = CloseHandle(process);
            result.map_err(|e| error(e.message()))?;
            Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
        }
    }

    pub struct Server {
        name: HSTRING,
        descriptor: PSECURITY_DESCRIPTOR,
        first: bool,
    }

    // SAFETY: the descriptor is only read by CreateNamedPipeW.
    unsafe impl Send for Server {}

    impl Drop for Server {
        fn drop(&mut self) {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe {
                let _ = LocalFree(HLOCAL(self.descriptor.0));
            }
        }
    }

    impl Server {
        pub fn new() -> std::io::Result<Self> {
            Self::named(pipe_name()?)
        }

        /// A pipe of another name with the same rules, such as the SSH agent's.
        pub fn named(name: String) -> std::io::Result<Self> {
            let sid = user_sid()?;
            let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)"));
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // SAFETY: valid SDDL string; the descriptor is freed on drop.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
                    .map_err(|e| error(e.message()))?;
            }
            Ok(Self {
                name: HSTRING::from(name),
                descriptor,
                first: true,
            })
        }

        /// Whether this server has created the pipe (and so owns its name).
        pub fn owns_name(&self) -> bool {
            !self.first
        }

        /// Waits for the next client and checks it is the Keycove host.
        pub fn accept(&mut self) -> std::io::Result<File> {
            let (file, client) = self.accept_any()?;
            let expected = sibling(HOST_EXE).ok_or_else(|| error(t("Couldn’t find the executable path")))?;
            if !same_path(&client, &expected) {
                return Err(error(tr!("Client rejected: {path}", path = client.display())));
            }
            Ok(file)
        }

        /// Waits for the next client of this user, whatever program it is, and says which one.
        pub fn accept_any(&mut self) -> std::io::Result<(File, PathBuf)> {
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: self.descriptor.0,
                bInheritHandle: false.into(),
            };
            let mut open_mode = PIPE_ACCESS_DUPLEX;
            if self.first {
                open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
            }
            // SAFETY: arguments are valid for the duration of the call.
            let handle = unsafe {
                CreateNamedPipeW(
                    &self.name,
                    open_mode,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    PIPE_UNLIMITED_INSTANCES,
                    64 * 1024,
                    64 * 1024,
                    0,
                    Some(&attributes),
                )
            };
            if handle.is_invalid() {
                return Err(std::io::Error::last_os_error());
            }
            self.first = false;
            // SAFETY: the handle is a fresh pipe we own; File closes it.
            let file = unsafe { File::from_raw_handle(handle.0) };
            // SAFETY: valid pipe handle.
            match unsafe { ConnectNamedPipe(handle, None) } {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => {}
                Err(e) => return Err(error(e.message())),
            }
            let mut pid = 0u32;
            // SAFETY: valid connected pipe handle.
            unsafe { GetNamedPipeClientProcessId(handle, &mut pid) }.map_err(|e| error(e.message()))?;
            let client = process_path(pid)?;
            Ok((file, client))
        }
    }

    /// Connects to the app and checks it is `keycove.exe` from this folder.
    pub fn connect() -> std::io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION: the server may identify, not impersonate, us.
        const SECURITY_IDENTIFICATION: u32 = 0x0001_0000 | 0x0010_0000;
        const ERROR_FILE_NOT_FOUND: i32 = 2;
        const ERROR_PIPE_BUSY: i32 = 231;
        let name = pipe_name()?;
        let open = || {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(&name)
        };
        // Between two clients the app is briefly without a free instance: the name is busy, or
        // for a moment not there at all. Wait that out instead of reporting Keycove as closed.
        let mut attempt = 0;
        let file = loop {
            match open() {
                Ok(file) => break file,
                Err(error) => {
                    let transient = match error.raw_os_error() {
                        Some(ERROR_PIPE_BUSY) => attempt < 30,
                        Some(ERROR_FILE_NOT_FOUND) => attempt < 3,
                        _ => false,
                    };
                    if !transient {
                        return Err(error);
                    }
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
        };
        let mut pid = 0u32;
        // SAFETY: valid pipe handle owned by `file`.
        unsafe { GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &mut pid) }
            .map_err(|e| error(e.message()))?;
        let server = process_path(pid)?;
        let expected = sibling(APP_EXE).ok_or_else(|| error(t("Couldn’t find the executable path")))?;
        if !same_path(&server, &expected) {
            return Err(error(tr!("Server rejected: {path}", path = server.display())));
        }
        Ok(file)
    }
}

#[cfg(windows)]
pub use imp::{Server, connect, pipe_name};
#[cfg(windows)]
pub use imp::user_sid;

#[cfg(unix)]
mod unix {
    use keycove_i18n::{t, tr};
    use super::{APP_EXE, HOST_EXE, same_path, sibling};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    fn error(message: impl Into<String>) -> std::io::Error {
        std::io::Error::other(message.into())
    }

    fn home() -> std::io::Result<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| error(t("Couldn’t find the home folder")))
    }

    /// Where the app listens: in Keycove's own folder of the user's (macOS), or the user's
    /// runtime folder (Linux).
    pub fn socket_path() -> std::io::Result<PathBuf> {
        #[cfg(target_os = "macos")]
        let dir = home()?.join("Library/Application Support/Keycove");
        #[cfg(not(target_os = "macos"))]
        let dir = match std::env::var_os("XDG_RUNTIME_DIR") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("keycove"),
            _ => home()?.join(".local/share/Keycove"),
        };
        Ok(dir.join("bridge.sock"))
    }

    /// The user and process at the other end of a connection.
    #[cfg(target_os = "macos")]
    fn peer(stream: &UnixStream) -> std::io::Result<(u32, i32)> {
        let fd = stream.as_raw_fd();
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: `fd` is a connected Unix socket; the out pointers are valid.
        if unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut pid: libc::pid_t = 0;
        let mut length = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        // SAFETY: LOCAL_PEERPID writes a pid_t into `pid`, whose size is passed.
        let status = unsafe { libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut length) };
        if status != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((uid, pid))
    }

    /// The user and process at the other end of a connection.
    #[cfg(not(target_os = "macos"))]
    fn peer(stream: &UnixStream) -> std::io::Result<(u32, i32)> {
        let mut credentials = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: SO_PEERCRED writes a ucred into `credentials`, whose size is passed.
        let status = unsafe {
            libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut credentials).cast(), &mut length)
        };
        if status != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((credentials.uid, credentials.pid))
    }

    /// The executable of a process.
    #[cfg(target_os = "macos")]
    fn process_path(pid: i32) -> std::io::Result<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the buffer is as large as the size passed.
        let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if length <= 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..length as usize])))
    }

    #[cfg(not(target_os = "macos"))]
    fn process_path(pid: i32) -> std::io::Result<PathBuf> {
        std::fs::read_link(format!("/proc/{pid}/exe"))
    }

    /// Checks that the other end is this user's and says which program it is.
    fn identify(stream: &UnixStream) -> std::io::Result<PathBuf> {
        let (uid, pid) = peer(stream)?;
        // SAFETY: geteuid has no preconditions.
        if uid != unsafe { libc::geteuid() } {
            return Err(error(t("Another user’s program was refused")));
        }
        process_path(pid)
    }

    pub struct Server {
        path: PathBuf,
        listener: Option<UnixListener>,
    }

    impl Drop for Server {
        fn drop(&mut self) {
            if self.listener.is_some() {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }

    impl Server {
        pub fn new() -> std::io::Result<Self> {
            Self::at(socket_path()?)
        }

        /// A socket at another path with the same rules. Names that are not a full path (the
        /// Windows pipe names) are not supported here.
        pub fn named(name: String) -> std::io::Result<Self> {
            let path = PathBuf::from(name);
            if !path.is_absolute() {
                return Err(error(t("Not supported")));
            }
            Self::at(path)
        }

        fn at(path: PathBuf) -> std::io::Result<Self> {
            let dir = path.parent().ok_or_else(|| error(t("Invalid path")))?;
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            if path.exists() {
                // A Keycove that still answers owns the name; a leftover socket is removed.
                if UnixStream::connect(&path).is_ok() {
                    return Ok(Self { path, listener: None });
                }
                std::fs::remove_file(&path)?;
            }
            let listener = UnixListener::bind(&path)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self { path, listener: Some(listener) })
        }

        /// Whether this server has created the socket (and so owns its name).
        pub fn owns_name(&self) -> bool {
            self.listener.is_some()
        }

        /// Waits for the next client and checks it is the Keycove host.
        pub fn accept(&mut self) -> std::io::Result<UnixStream> {
            let (stream, client) = self.accept_any()?;
            let expected = sibling(HOST_EXE).ok_or_else(|| error(t("Couldn’t find the executable path")))?;
            if !same_path(&client, &expected) {
                return Err(error(tr!("Client rejected: {path}", path = client.display())));
            }
            Ok(stream)
        }

        /// Waits for the next client of this user, whatever program it is, and says which one.
        pub fn accept_any(&mut self) -> std::io::Result<(UnixStream, PathBuf)> {
            let listener = self.listener.as_ref().ok_or_else(|| error(t("Keycove is already running")))?;
            let (stream, _) = listener.accept()?;
            let client = identify(&stream)?;
            Ok((stream, client))
        }
    }

    /// Connects to the app and checks it is `keycove` from this folder.
    pub fn connect() -> std::io::Result<UnixStream> {
        connect_to(&socket_path()?)
    }

    fn connect_to(path: &Path) -> std::io::Result<UnixStream> {
        let stream = UnixStream::connect(path)?;
        let server = identify(&stream)?;
        let expected = sibling(APP_EXE).ok_or_else(|| error(t("Couldn’t find the executable path")))?;
        if !same_path(&server, &expected) {
            return Err(error(tr!("Server rejected: {path}", path = server.display())));
        }
        Ok(stream)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::{Read, Write};

        #[test]
        fn talks_only_to_this_user_and_knows_the_program() {
            let dir = std::env::temp_dir().join(format!("keycove-pipe-{}", std::process::id()));
            let path = dir.join("bridge.sock");
            let mut server = Server::at(path.clone()).unwrap();
            assert!(server.owns_name());
            let client = std::thread::spawn({
                let path = path.clone();
                move || {
                    // Stays connected until answered, as the host does.
                    let mut stream = UnixStream::connect(&path).unwrap();
                    stream.write_all(b"ping").unwrap();
                    let mut answer = [0u8; 4];
                    stream.read_exact(&mut answer).unwrap();
                    answer
                }
            });
            let (mut stream, program) = server.accept_any().unwrap();
            // Both ends are this test program.
            assert!(same_path(&program, &std::env::current_exe().unwrap()));
            let mut text = [0u8; 4];
            stream.read_exact(&mut text).unwrap();
            assert_eq!(&text, b"ping");
            stream.write_all(b"pong").unwrap();
            assert_eq!(&client.join().unwrap(), b"pong");
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            // A second server finds the name taken; its probe is not the host (this test program
            // is not keycove-host), so the app's own check refuses it.
            assert!(!Server::at(path.clone()).unwrap().owns_name());
            assert!(server.accept().is_err());
            drop(server);
            assert!(!path.exists());
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(unix)]
pub use unix::{Server, connect, socket_path};
