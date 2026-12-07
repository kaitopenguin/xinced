use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::thread;
use xinced_proto::{read_frame, write_frame, ClientRequest, DaemonResponse, IpcError};

pub struct IpcCommand {
    pub req: ClientRequest,
    pub reply: std::sync::mpsc::SyncSender<DaemonResponse>,
}

pub fn spawn_ipc_server(cmd_tx: Sender<IpcCommand>) -> Result<(), IpcError> {
    #[cfg(windows)]
    {
        use std::net::TcpListener;
        let listener = TcpListener::bind(xinced_proto::WINDOWS_IPC_ADDR)?;
        thread::Builder::new()
            .name("xincedd-ipc".to_string())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let tx = cmd_tx.clone();
                    thread::spawn(move || handle_client(stream, tx));
                }
            })
            .map_err(|e| IpcError::Connection(e.to_string()))?;
        Ok(())
    }

    #[cfg(unix)]
    {
        use std::os::unix::net::UnixListener;
        let _ = std::fs::remove_file(xinced_proto::UNIX_IPC_PATH);
        let listener = UnixListener::bind(xinced_proto::UNIX_IPC_PATH)?;
        thread::Builder::new()
            .name("xincedd-ipc".to_string())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let tx = cmd_tx.clone();
                    thread::spawn(move || handle_client(stream, tx));
                }
            })
            .map_err(|e| IpcError::Connection(e.to_string()))?;
        Ok(())
    }
}

fn handle_client<S: Read + Write>(mut stream: S, cmd_tx: Sender<IpcCommand>) {
    loop {
        let Ok(req) = read_frame::<_, ClientRequest>(&mut stream) else {
            break;
        };
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        if cmd_tx
            .send(IpcCommand {
                req,
                reply: reply_tx,
            })
            .is_err()
        {
            break;
        }
        let resp = reply_rx
            .recv()
            .unwrap_or_else(|_| DaemonResponse::Error("daemon busy".to_string()));
        if write_frame(&mut stream, &resp).is_err() {
            break;
        }
    }
}
