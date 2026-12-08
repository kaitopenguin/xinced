use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use xinced_proto::{
    read_frame, write_frame, ClientRequest, DaemonResponse, DaemonState, IpcError, TrackMeta,
};

#[cfg(windows)]
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;

pub struct IpcClient {
    #[cfg(windows)]
    stream: Option<TcpStream>,
    #[cfg(unix)]
    stream: Option<UnixStream>,
}

impl IpcClient {
    #[must_use]
    pub const fn new() -> Self {
        Self { stream: None }
    }

    pub fn disconnect(&mut self) {
        self.stream = None;
    }

    pub fn restart_stale_daemon(&mut self) -> Result<(), IpcError> {
        self.stream = None;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = Command::new("taskkill")
                .args(["/F", "/IM", "xincedd.exe"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        #[cfg(unix)]
        {
            let _ = Command::new("killall").args(["-9", "xincedd"]).status();
            let _ = std::fs::remove_file(xinced_proto::UNIX_IPC_PATH);
        }
        thread::sleep(Duration::from_millis(250));
        self.ensure_connected_or_spawn()
    }

    pub fn ensure_connected_or_spawn(&mut self) -> Result<(), IpcError> {
        if self.connect().is_ok() {
            return Ok(());
        }

        // Auto-launch background daemon next to UI executable
        let daemon_exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| {
                #[cfg(windows)]
                { d.join("xincedd.exe") }
                #[cfg(unix)]
                { d.join("xincedd") }
            }))
            .unwrap_or_else(|| {
                #[cfg(windows)]
                { std::path::PathBuf::from("xincedd.exe") }
                #[cfg(unix)]
                { std::path::PathBuf::from("./xincedd") }
            });

        let mut cmd = Command::new(&daemon_exe);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let _ = cmd.spawn();

        for _ in 0..25 {
            thread::sleep(Duration::from_millis(80));
            if self.connect().is_ok() {
                return Ok(());
            }
        }

        Err(IpcError::Connection("could not reach xincedd".to_string()))
    }

    fn connect(&mut self) -> Result<(), IpcError> {
        #[cfg(windows)]
        {
            let s = TcpStream::connect(xinced_proto::WINDOWS_IPC_ADDR)?;
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
            self.stream = Some(s);
            Ok(())
        }
        #[cfg(unix)]
        {
            let s = UnixStream::connect(xinced_proto::UNIX_IPC_PATH)?;
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
            self.stream = Some(s);
            Ok(())
        }
    }

    pub fn request(&mut self, req: &ClientRequest) -> Result<DaemonResponse, IpcError> {
        if self.stream.is_none() {
            self.connect()?;
        }
        let read_timeout = match req {
            ClientRequest::RescanLibrary | ClientRequest::GetLibrary => Duration::from_secs(30),
            _ => Duration::from_millis(800),
        };
        let Some(stream) = self.stream.as_mut() else {
            return Err(IpcError::Connection("not connected".to_string()));
        };
        let _ = stream.set_read_timeout(Some(read_timeout));
        if let Err(e) = write_frame(stream, req) {
            self.stream = None;
            return Err(e);
        }
        match read_frame(stream) {
            Ok(resp) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
                Ok(resp)
            }
            Err(e) => {
                self.stream = None;
                Err(e)
            }
        }
    }

    pub fn get_state(&mut self) -> Result<DaemonState, IpcError> {
        match self.request(&ClientRequest::GetState)? {
            DaemonResponse::State(s) => Ok(s),
            DaemonResponse::Error(e) => Err(IpcError::Connection(e)),
            _ => Err(IpcError::Codec("unexpected response".to_string())),
        }
    }

    pub fn get_library(&mut self) -> Result<Vec<TrackMeta>, IpcError> {
        match self.request(&ClientRequest::GetLibrary)? {
            DaemonResponse::Library(v) => Ok(v),
            DaemonResponse::Error(e) => Err(IpcError::Connection(e)),
            _ => Err(IpcError::Codec("unexpected response".to_string())),
        }
    }
}
