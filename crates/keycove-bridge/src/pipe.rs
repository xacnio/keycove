//! The named pipe between the native host and the app.
//!
//! * Its name carries the user's SID and its DACL lets only that user (and SYSTEM) in.
//! * Remote clients are refused; the first instance is created exclusively, so another
//!   process cannot squat on the name.
//! * The app checks that the client is `keycove-host.exe` next to `keycove.exe`, and the host
//!   checks that the server is that `keycove.exe`.

#[cfg(not(windows))]
use std::fs::File;
use std::path::{Path, PathBuf};

pub const APP_EXE: &str = "keycove.exe";
pub const HOST_EXE: &str = "keycove-host.exe";

/// The sibling executable `name` in the folder of the running one.
pub fn sibling(name: &str) -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|dir| dir.join(name))
}

fn same_path(a: &Path, b: &Path) -> bool {
    let normalize = |path: &Path| {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        canonical.to_string_lossy().to_lowercase()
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

#[cfg(not(windows))]
pub struct Server;

#[cfg(not(windows))]
impl Server {
    pub fn new() -> std::io::Result<Self> {
        Err(std::io::Error::other(keycove_i18n::t("Not supported")))
    }

    pub fn named(_name: String) -> std::io::Result<Self> {
        Err(std::io::Error::other(keycove_i18n::t("Not supported")))
    }

    pub fn accept(&mut self) -> std::io::Result<File> {
        Err(std::io::Error::other(keycove_i18n::t("Not supported")))
    }

    pub fn accept_any(&mut self) -> std::io::Result<(File, PathBuf)> {
        Err(std::io::Error::other(keycove_i18n::t("Not supported")))
    }

    pub fn owns_name(&self) -> bool {
        false
    }
}

#[cfg(not(windows))]
pub fn connect() -> std::io::Result<File> {
    Err(std::io::Error::other(keycove_i18n::t("Not supported")))
}
