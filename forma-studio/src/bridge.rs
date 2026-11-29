//! Serialize action requests on the thread that owns the Solid model.
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::Duration,
};

pub fn directory() -> io::Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?)
            .join(".openscad-viewer"),
    )
}
pub struct Listener {
    socket: UnixListener,
    _lock: fs::File,
}

pub fn listen() -> io::Result<Listener> {
    let dir = directory()?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("native.lock"))?;
    lock.try_lock()
        .map_err(|_| io::Error::new(io::ErrorKind::AddrInUse, "Native editor already running"))?;
    let path = dir.join("native.sock");
    if path.exists() {
        fs::remove_file(&path)?;
    }
    let socket = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(Listener {
        socket,
        _lock: lock,
    })
}

impl Listener {
    pub fn serve(self, mut dispatch: impl FnMut(Value) -> Result<Value, String>) -> io::Result<()> {
        for mut client in self.socket.incoming().flatten() {
            let result = (|| -> Result<Value, String> {
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .map_err(|e| e.to_string())?;
                client
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .map_err(|e| e.to_string())?;
                let mut line = String::new();
                BufReader::new((&client).take(2_000_001))
                    .read_line(&mut line)
                    .map_err(|e| e.to_string())?;
                if !line.ends_with('\n') || line.len() > 2_000_000 {
                    return Err("Invalid request size".into());
                }
                let input = serde_json::from_str(&line).map_err(|e| e.to_string())?;
                Ok(match dispatch(input) {
                    Ok(result) => json!({"result":result}),
                    Err(error) => json!({"error":error}),
                })
            })();
            let _ = writeln!(client, "{}", result.unwrap_or_else(|e| json!({"error":e})));
        }
        Ok(())
    }
}
pub fn call(request: &Value) -> io::Result<Value> {
    let mut stream = UnixStream::connect(directory()?.join("native.sock"))?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    writeln!(stream, "{request}")?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}
