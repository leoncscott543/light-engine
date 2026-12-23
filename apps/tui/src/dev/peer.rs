use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub struct PeerHost(Child);

impl Drop for PeerHost {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub fn prepare(
    root: &Path,
    mut args: Vec<OsString>,
) -> io::Result<(Vec<OsString>, Option<PeerHost>)> {
    if args
        .iter()
        .any(|arg| arg == "--connect" || arg == "--connect-tls")
    {
        return Ok((args, None));
    }
    let dev = root.join("target/simtui-dev");
    let target = dev.join("build");
    fs::create_dir_all(&dev)?;
    let output = File::create(dev.join("backend.log"))?;
    eprintln!(
        "light-dev: preparing persistent peer; diagnostics: {}",
        dev.join("backend.log").display()
    );
    let status = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "build",
            "--locked",
            "-p",
            "light_zenoh",
            "--features",
            "host",
            "--bin",
            "light-zenoh-host",
            "--target-dir",
        ])
        .arg(&target)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(
            "backend build failed; see target/simtui-dev/backend.log, or attach with --connect",
        ));
    }
    let reserve = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = reserve.local_addr()?;
    drop(reserve);
    let mut command = Command::new(
        target
            .join("debug")
            .join(format!("light-zenoh-host{}", std::env::consts::EXE_SUFFIX)),
    );
    command.args(["--listen", &endpoint.to_string()]);
    if let Some(pair) = args.windows(2).find(|pair| pair[0] == "--seed") {
        command.arg("--seed").arg(&pair[1]);
    }
    let mut peer = PeerHost(
        command
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()?,
    );
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(status) = peer.0.try_wait()? {
            return Err(io::Error::other(format!(
                "peer exited with {status}; see target/simtui-dev/backend.log"
            )));
        }
        if TcpStream::connect_timeout(&endpoint, Duration::from_millis(30)).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "peer did not open its endpoint",
            ));
        }
        thread::sleep(Duration::from_millis(30));
    }
    args.extend(["--connect".into(), endpoint.to_string().into()]);
    Ok((args, Some(peer)))
}
