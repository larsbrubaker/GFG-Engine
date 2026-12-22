// Helpers for the bridge tests: a scratch folder per test, a fake HTTP server on 127.0.0.1 that
// answers one request (or a sequence of them) with canned replies and hands back what it received, and a run of the
// command line with a test's own Context (never the developer's environment).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use gfg_art::cli::{run_in, Context};

/// A fresh, empty folder under the system's temp folder, unique to this process and call.
pub fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("gfg-art-test-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch folder");
    dir
}

/// One request as the fake server saw it.
#[derive(Debug)]
pub struct Received {
    pub request_line: String,
    /// Header names lowercased.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Starts a server that answers one request with `status` and the JSON `body`. Returns its base
/// URL (`http://127.0.0.1:<port>/v1`) and a receiver for what it was sent.
pub fn fake_api(status: u16, body: String) -> (String, mpsc::Receiver<Received>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
    let port = listener.local_addr().expect("local address").port();
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        let _ = send.send(answer(stream, status, body.as_bytes()));
    });
    (format!("http://127.0.0.1:{port}/v1"), receive)
}

/// Reads one request from `stream` and answers it with `status` and `body`, closing it.
fn answer(stream: std::net::TcpStream, status: u16, body: &[u8]) -> Received {
    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
    let mut request_line = String::new();
    reader.read_line(&mut request_line).expect("request line");
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("header line");
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().to_string()));
        }
    }
    let length: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .map(|(_, v)| v.parse().expect("content-length"))
        .unwrap_or(0);
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).expect("body");
    let head = format!(
        "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: \
         {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut stream = stream;
    stream.write_all(head.as_bytes()).expect("reply");
    stream.write_all(body).expect("reply");
    stream.flush().expect("flush");
    Received {
        request_line: request_line.trim_end().to_string(),
        headers,
        // A form's pictures are bytes: what is not text in them reads as the replacement mark.
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Writes a bridge settings file into `dir` pointing at `endpoint`, and returns its path.
pub fn settings(dir: &Path, endpoint: &str) -> PathBuf {
    let path = dir.join("bridge.json");
    let text = format!(
        "{{\"format\": 1, \"model\": \"test-image-model\", \"endpoint\": \"{endpoint}\", \
         \"size\": \"1024x1024\", \"quality\": \"medium\", \"blender\": \"5.3\"}}"
    );
    std::fs::write(&path, text).expect("write settings");
    path
}

/// Runs the command line in `dir` with `key` as the environment's keys (OpenAI's and Meshy's)
/// and the process's own
/// `BLENDER`, so a Blender test finds the Blender the machine has.
/// Returns what it printed, or its error message.
pub fn run(dir: &Path, key: Option<&str>, args: &[&str]) -> Result<String, String> {
    let context = Context {
        cwd: dir.to_path_buf(),
        key_from_env: key.map(str::to_string),
        meshy_key_from_env: key.map(str::to_string),
        blender_from_env: std::env::var_os(gfg_art::blender::BLENDER_VAR),
        ..Context::default()
    };
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let mut out = Vec::new();
    run_in(&args, &context, &mut out).map_err(|e| e.to_string())?;
    Ok(String::from_utf8(out).expect("UTF-8 output"))
}
