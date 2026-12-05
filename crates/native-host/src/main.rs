//! Native Messaging bridge for the browser extension.
//!
//! The browser starts this process for each `sendNativeMessage` (or keeps it for a
//! `connectNative` port) and talks over stdin/stdout. Each request is forwarded to the running
//! app; if the app is not running it is started in the background first.
//!
//! `hizir-native-host --install` / `--uninstall` registers it with the installed browsers.

use std::{
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use hizir_native_host::{
    discovery::{self, Endpoint},
    framing, install,
    protocol::{Envelope, Request, Response},
};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// Resolving a video page with yt-dlp can take several seconds.
const IO_TIMEOUT: Duration = Duration::from_secs(60);
const STARTUP_WAIT: Duration = Duration::from_secs(10);

fn main() {
    let argument = std::env::args().nth(1);
    let code = match argument.as_deref() {
        Some("--install") => run_install(),
        Some("--uninstall") => match install::uninstall() {
            Ok(()) => 0,
            Err(error) => fail(&error),
        },
        // Browsers pass the caller origin (and on Windows a window handle) as arguments.
        _ => match serve(&mut io::stdin().lock(), &mut io::stdout().lock()) {
            Ok(()) => 0,
            Err(error) => fail(&error),
        },
    };
    std::process::exit(code);
}

fn fail(error: &io::Error) -> i32 {
    eprintln!("hizir-native-host: {error}");
    1
}

fn run_install() -> i32 {
    let installed = std::env::current_exe().and_then(|exe| install::install(&exe));
    match installed {
        Ok(paths) if paths.is_empty() => {
            eprintln!("no supported browser found");
            1
        }
        Ok(paths) => {
            for path in paths {
                println!("{}", path.display());
            }
            0
        }
        Err(error) => fail(&error),
    }
}

fn serve(input: &mut impl io::Read, output: &mut impl Write) -> io::Result<()> {
    while let Some(message) = framing::read_message(input)? {
        let response = match serde_json::from_slice::<Request>(&message) {
            Ok(request) => forward(&request),
            Err(error) => Response::error(format!("invalid request: {error}")),
        };
        let body = serde_json::to_vec(&response).map_err(io::Error::other)?;
        framing::write_message(output, &body)?;
    }
    Ok(())
}

fn forward(request: &Request) -> Response {
    let Some(dir) = discovery::app_data_dir() else {
        return Response::error("no data directory");
    };
    let result = send(&dir, request).or_else(|_| {
        launch_app()?;
        wait_and_send(&dir, request)
    });
    result.unwrap_or_else(|error| Response::error(format!("app unreachable: {error}")))
}

fn wait_and_send(dir: &Path, request: &Request) -> io::Result<Response> {
    let deadline = Instant::now() + STARTUP_WAIT;
    loop {
        match send(dir, request) {
            Ok(response) => return Ok(response),
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(_) => thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn send(dir: &Path, request: &Request) -> io::Result<Response> {
    let Endpoint { port, token } = discovery::read(dir)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut line = serde_json::to_vec(&Envelope {
        token,
        request: request.clone(),
    })
    .map_err(io::Error::other)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    serde_json::from_str(&reply).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Starts the desktop app hidden. The host is installed next to the app binary.
fn launch_app() -> io::Result<()> {
    let app = app_binary()?;
    Command::new(app)
        .arg("--hidden")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

fn app_binary() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let name = if cfg!(windows) {
        "hizir-desktop.exe"
    } else {
        "hizir-desktop"
    };
    let path = exe.with_file_name(name);
    if path.exists() {
        Ok(path)
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "desktop app not found",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_json_gets_an_error_response() {
        let mut input = Vec::new();
        framing::write_message(&mut input, b"not json").unwrap();
        let mut output = Vec::new();
        serve(&mut input.as_slice(), &mut output).unwrap();
        let reply = framing::read_message(&mut output.as_slice())
            .unwrap()
            .unwrap();
        let response: Response = serde_json::from_slice(&reply).unwrap();
        assert!(!response.ok);
    }
}
