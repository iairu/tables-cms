//! Talking to Ollama, wherever it runs on this computer.
//!
//! Ollama listens on port 11434. On Windows it can be installed as a Windows
//! program or inside WSL; the editor can itself run on Windows or inside
//! WSL; on macOS and Linux it is a program like any other. [`candidates`]
//! lists the addresses worth trying for each of those pairings, and
//! [`discover`] takes the first that answers.
//!
//! Two things can still stand between the editor and an installed Ollama,
//! and [`discover`] deals with both:
//!
//! - **It is not running.** An Ollama that is installed but silent is
//!   started (`ollama serve`), on this system or inside WSL.
//! - **The editor runs on Windows, Ollama only inside WSL, and Windows
//!   cannot reach into WSL** (localhost forwarding switched off, or Ollama
//!   bound to WSL's own localhost). Then requests are carried by `wsl.exe`
//!   itself: `curl` is run inside WSL against Ollama's localhost and its
//!   answer read back, so no network path between the two is needed.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::{AssistError, Model, Result};

/// The port Ollama listens on unless told otherwise.
pub const PORT: u16 = 11434;

/// Where an address comes from, in words for the person using the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The address written in the software settings.
    Settings,
    /// The `OLLAMA_HOST` environment variable.
    Environment,
    /// This computer: Ollama for Windows, macOS or Linux, or Ollama inside
    /// WSL reached through WSL's forwarding of localhost.
    Local,
    /// Ollama inside WSL, reached by the address of the WSL machine.
    Wsl,
    /// Ollama inside WSL, reached by running requests through `wsl.exe`.
    WslRelay,
    /// Ollama for Windows, reached from an editor running inside WSL.
    WindowsHost,
}

impl Place {
    pub fn text(self) -> &'static str {
        match self {
            Place::Settings => "the address in the settings",
            Place::Environment => "OLLAMA_HOST",
            Place::Local => "this computer",
            Place::Wsl => "WSL",
            Place::WslRelay => "WSL, through wsl.exe",
            Place::WindowsHost => "Windows, from inside WSL",
        }
    }
}

/// An Ollama that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// `http://host:port`, without a slash at the end.
    pub base: String,
    pub place: Place,
    /// The models it has, as it names them.
    pub models: Vec<String>,
}

/// An address as Ollama's own `OLLAMA_HOST` allows it written: with or
/// without `http://`, with or without a port. `0.0.0.0` means every
/// interface when serving; to reach it, this computer will do.
pub fn normalise(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/');
    if address.is_empty() {
        return None;
    }
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) => (scheme, rest),
        None => ("http", address),
    };
    let rest = rest.replace("0.0.0.0", "127.0.0.1");
    let has_port = rest
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()));
    if has_port || scheme == "https" {
        Some(format!("{scheme}://{rest}"))
    } else {
        Some(format!("{scheme}://{rest}:{PORT}"))
    }
}

/// The first IPv4 address in a text such as the output of `hostname -I`.
fn first_ipv4(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|word| {
            let parts: Vec<&str> = word.split('.').collect();
            parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok())
        })
        .map(str::to_string)
}

/// A command that opens no console window behind the editor on Windows.
fn quiet(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// The output of a short command, or nothing if it is missing or fails.
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let mut command = quiet(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    // wsl.exe answers in UTF-16; dropping the zero bytes is enough for the
    // digits and dots looked for here.
    let text: Vec<u8> = output
        .stdout
        .into_iter()
        .filter(|byte| *byte != 0)
        .collect();
    Some(String::from_utf8_lossy(&text).to_string())
}

/// Whether this program runs inside WSL.
fn inside_wsl() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/version")
            .is_ok_and(|version| version.to_lowercase().contains("microsoft"))
}

/// The addresses to try, best first, without doubles.
pub fn candidates(setting: &str) -> Vec<(String, Place)> {
    let mut list: Vec<(String, Place)> = Vec::new();
    let mut add = |address: Option<String>, place: Place| {
        if let Some(address) = address {
            if !list.iter().any(|(known, _)| known == &address) {
                list.push((address, place));
            }
        }
    };
    add(normalise(setting), Place::Settings);
    add(
        std::env::var("OLLAMA_HOST")
            .ok()
            .and_then(|host| normalise(&host)),
        Place::Environment,
    );
    add(normalise("127.0.0.1"), Place::Local);
    if cfg!(windows) {
        // Ollama inside WSL, when localhost is not forwarded (it has to
        // listen on 0.0.0.0 there for this to work).
        let address = output_of("wsl.exe", &["hostname", "-I"]).and_then(|text| first_ipv4(&text));
        add(address.and_then(|ip| normalise(&ip)), Place::Wsl);
    }
    if inside_wsl() {
        // Ollama for Windows, seen from WSL: the Windows side is the default
        // gateway, or the name server WSL writes into resolv.conf.
        let gateway =
            output_of("ip", &["route", "show", "default"]).and_then(|text| first_ipv4(&text));
        add(gateway.and_then(|ip| normalise(&ip)), Place::WindowsHost);
        let resolver = std::fs::read_to_string("/etc/resolv.conf")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find(|line| line.trim_start().starts_with("nameserver"))
                    .and_then(first_ipv4)
            });
        add(resolver.and_then(|ip| normalise(&ip)), Place::WindowsHost);
    }
    list
}

fn agent(connect: Duration, read: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(connect)
        .timeout_read(read)
        .build()
}

/// A way to run a program inside WSL: `wsl.exe -e` on Windows. Tests put
/// another program in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub program: String,
    pub args: Vec<String>,
}

impl Relay {
    /// The default WSL distribution.
    pub fn wsl() -> Self {
        Relay {
            program: "wsl.exe".into(),
            args: vec!["-e".into()],
        }
    }

    fn command(&self) -> Command {
        let mut command = quiet(&self.program);
        command.args(&self.args);
        command
    }

    /// Whether Ollama is installed on the other side.
    fn has_ollama(&self) -> bool {
        let mut command = self.command();
        command
            .args(["sh", "-lc", "command -v ollama"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.status().is_ok_and(|status| status.success())
    }

    /// Starts `ollama serve` on the other side and leaves it running.
    fn serve(&self) -> bool {
        let mut command = self.command();
        command
            .args(["sh", "-lc", "exec ollama serve"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.spawn().is_ok()
    }

    /// Sends a request to Ollama's own localhost on the other side with
    /// `curl`, and reads the answer back.
    fn request(&self, base: &str, path: &str, body: Option<&Value>, seconds: u64) -> Result<Value> {
        let mut command = self.command();
        command.args(["curl", "-sS", "-m", &seconds.to_string()]);
        if body.is_some() {
            command.args([
                "-H",
                "Content-Type: application/json",
                "-X",
                "POST",
                "--data-binary",
                "@-",
            ]);
        }
        command
            .arg(format!("{base}{path}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| AssistError::Unreachable(format!("{}: {error}", self.program)))?;
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(body) = body {
                // A closed pipe shows up as a failed curl below.
                let _ = stdin.write_all(body.to_string().as_bytes());
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|error| AssistError::Unreachable(error.to_string()))?;
        if !output.status.success() {
            let said: Vec<u8> = output
                .stderr
                .into_iter()
                .filter(|byte| *byte != 0)
                .collect();
            let said = String::from_utf8_lossy(&said).trim().to_string();
            return Err(AssistError::Unreachable(if said.is_empty() {
                "curl inside WSL failed".to_string()
            } else {
                said
            }));
        }
        serde_json::from_slice(&output.stdout).map_err(|error| {
            AssistError::Model(format!("Ollama's answer could not be read: {error}"))
        })
    }
}

/// How requests get to an Ollama.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Over HTTP from this program.
    Direct,
    /// Carried by a program that runs `curl` next to Ollama.
    Through(Relay),
}

fn direct(agent: &ureq::Agent, base: &str, path: &str, body: Option<&Value>) -> Result<Value> {
    let url = format!("{base}{path}");
    let response = match body {
        Some(body) => agent.post(&url).send_json(body.clone()),
        None => agent.get(&url).call(),
    };
    match response {
        Ok(response) => response
            .into_json()
            .map_err(|error| AssistError::Model(error.to_string())),
        // Ollama's own errors come with a status and a JSON body.
        Err(ureq::Error::Status(_, response)) => Ok(response
            .into_json()
            .unwrap_or_else(|_| serde_json::json!({"error": "Ollama refused the request."}))),
        Err(error) => Err(AssistError::Unreachable(error.to_string())),
    }
}

fn names(answer: &Value) -> Option<Vec<String>> {
    let models = answer.get("models")?.as_array()?;
    Some(
        models
            .iter()
            .filter_map(|model| model.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect(),
    )
}

/// The models of the Ollama at `base`, or nothing if none answers there.
pub fn models_at(base: &str) -> Option<Vec<String>> {
    let agent = agent(Duration::from_millis(1200), Duration::from_secs(4));
    names(&direct(&agent, base, "/api/tags", None).ok()?)
}

/// The models of the Ollama on the other side of a relay.
pub fn models_through(relay: &Relay) -> Option<Vec<String>> {
    names(&relay.request(LOCAL, "/api/tags", None, 4).ok()?)
}

/// Ollama's own localhost.
const LOCAL: &str = "http://127.0.0.1:11434";

/// The Ollama program on this system, if it is installed: on the `PATH`,
/// or where its installers put it. A program started from the Dock or the
/// Start menu often has a shorter `PATH` than a terminal.
pub fn local_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ollama.exe"
    } else {
        "ollama"
    };
    let mut places: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        places.extend(
            [
                "/usr/local/bin",
                "/opt/homebrew/bin",
                "/Applications/Ollama.app/Contents/Resources",
            ]
            .map(PathBuf::from),
        );
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            places.push(PathBuf::from(local).join("Programs").join("Ollama"));
        }
    } else {
        places.extend(["/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    places
        .into_iter()
        .map(|place| place.join(name))
        .find(|file| file.is_file())
}

/// Starts an installed but silent Ollama: on this system, or inside WSL
/// when the editor runs on Windows and Ollama is only there. The server is
/// left running, as if started by hand.
fn start() -> bool {
    if let Some(binary) = local_binary() {
        let mut command = quiet(&binary.to_string_lossy());
        command
            .arg("serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        return command.spawn().is_ok();
    }
    if cfg!(windows) {
        let relay = Relay::wsl();
        return relay.has_ollama() && relay.serve();
    }
    false
}

/// One look at every way in: the addresses, then, on Windows, through WSL.
fn look(tried: &[(String, Place)]) -> Option<Found> {
    for (base, place) in tried {
        if let Some(models) = models_at(base) {
            return Some(Found {
                base: base.clone(),
                place: *place,
                models,
            });
        }
    }
    if cfg!(windows) {
        if let Some(models) = models_through(&Relay::wsl()) {
            return Some(Found {
                base: LOCAL.to_string(),
                place: Place::WslRelay,
                models,
            });
        }
    }
    None
}

/// Looks for Ollama: at every candidate address, then through WSL; if it
/// is installed but not running, starts it and waits for it to answer.
pub fn discover(setting: &str) -> Result<Found> {
    let tried = candidates(setting);
    if let Some(found) = look(&tried) {
        return Ok(found);
    }
    if start() {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(700));
            if let Some(found) = look(&tried) {
                return Ok(found);
            }
        }
    }
    let tried: Vec<&str> = tried.iter().map(|(base, _)| base.as_str()).collect();
    Err(AssistError::NotFound(tried.join(", ")))
}

/// The model to use: the wanted one if Ollama has it, else the first of a
/// few that are known to call tools well, else the first there is.
pub fn pick_model(models: &[String], wanted: &str) -> Option<String> {
    let wanted = wanted.trim();
    if !wanted.is_empty() {
        let found = models
            .iter()
            .find(|model| *model == wanted || model.split(':').next() == Some(wanted));
        if let Some(found) = found {
            return Some(found.clone());
        }
    }
    const GOOD: &[&str] = &[
        "qwen3", "qwen2.5", "llama3.3", "llama3.2", "llama3.1", "mistral",
    ];
    for family in GOOD {
        if let Some(found) = models.iter().find(|model| model.starts_with(family)) {
            return Some(found.clone());
        }
    }
    models.first().cloned()
}

/// One model of one Ollama.
pub struct Ollama {
    base: String,
    model: String,
    route: Route,
    agent: ureq::Agent,
}

impl Ollama {
    pub fn new(base: &str, model: &str) -> Self {
        Ollama {
            base: base.trim_end_matches('/').to_string(),
            model: model.to_string(),
            route: Route::Direct,
            // A local model can take minutes over a long answer.
            agent: agent(Duration::from_secs(5), Duration::from_secs(900)),
        }
    }

    /// The Ollama that [`discover`] found, by the way it was found.
    pub fn found(found: &Found, model: &str) -> Self {
        let mut ollama = Ollama::new(&found.base, model);
        if found.place == Place::WslRelay {
            ollama.route = Route::Through(Relay::wsl());
        }
        ollama
    }

    /// An Ollama reached through a relay.
    pub fn through(relay: Relay, base: &str, model: &str) -> Self {
        let mut ollama = Ollama::new(base, model);
        ollama.route = Route::Through(relay);
        ollama
    }
}

impl Model for Ollama {
    fn chat(&self, messages: &[Value], tools: &[Value]) -> Result<Value> {
        let body = json!({
            "model": self.model,
            "messages": messages,
            "tools": tools,
            "stream": false,
        });
        let answer = match &self.route {
            Route::Direct => direct(&self.agent, &self.base, "/api/chat", Some(&body))?,
            Route::Through(relay) => relay.request(&self.base, "/api/chat", Some(&body), 900)?,
        };
        if let Some(error) = answer.get("error").and_then(Value::as_str) {
            return Err(AssistError::Model(error.to_string()));
        }
        answer
            .get("message")
            .cloned()
            .ok_or_else(|| AssistError::Model("Ollama answered without a message.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_the_way_ollama_writes_them() {
        assert_eq!(normalise(""), None);
        assert_eq!(normalise("localhost").unwrap(), "http://localhost:11434");
        assert_eq!(
            normalise("0.0.0.0:11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            normalise("http://172.20.1.5/").unwrap(),
            "http://172.20.1.5:11434"
        );
        assert_eq!(
            normalise("192.168.1.9:8080").unwrap(),
            "http://192.168.1.9:8080"
        );
        assert_eq!(
            normalise("https://ollama.lan").unwrap(),
            "https://ollama.lan"
        );
    }

    #[test]
    fn the_setting_comes_first_and_this_computer_is_always_tried() {
        let list = candidates("10.0.0.7");
        assert_eq!(
            list[0],
            ("http://10.0.0.7:11434".to_string(), Place::Settings)
        );
        assert!(list
            .iter()
            .any(|(base, _)| base == "http://127.0.0.1:11434"));
        let plain = candidates("127.0.0.1");
        let local = plain
            .iter()
            .filter(|(base, _)| base == "http://127.0.0.1:11434");
        assert_eq!(local.count(), 1, "no address is tried twice");
    }

    #[test]
    fn an_address_is_found_in_what_wsl_and_ip_print() {
        assert_eq!(
            first_ipv4("172.28.112.1 fe80::1\n").unwrap(),
            "172.28.112.1"
        );
        assert_eq!(
            first_ipv4("default via 172.28.96.1 dev eth0 proto kernel").unwrap(),
            "172.28.96.1"
        );
        assert_eq!(
            first_ipv4("nameserver 10.255.255.254").unwrap(),
            "10.255.255.254"
        );
        assert_eq!(first_ipv4("no address 1.2.3 here"), None);
    }

    /// An Ollama of a few lines: it lists one model, and answers a chat
    /// with what it was sent, or with an error for a model it lacks.
    fn stand_in() -> String {
        use std::io::{BufRead, BufReader, Read};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let (status, answer) = if first.starts_with("GET /api/tags") {
                    ("200 OK", json!({"models": [{"name": "qwen3:8b"}]}))
                } else {
                    let sent: Value = serde_json::from_slice(&body).unwrap();
                    if sent["model"] == "qwen3:8b" {
                        let said = sent["messages"][0]["content"].clone();
                        let tools = sent["tools"].as_array().unwrap().len();
                        (
                            "200 OK",
                            json!({"message": {"role": "assistant", "content": said, "tools": tools}}),
                        )
                    } else {
                        (
                            "404 Not Found",
                            json!({"error": "model not found, try pulling it first"}),
                        )
                    }
                };
                let answer = answer.to_string();
                let mut stream = reader.into_inner();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        base
    }

    fn hello() -> Vec<Value> {
        vec![json!({"role": "user", "content": "Ahoj, čo vieš?"})]
    }

    #[test]
    fn ollama_is_found_and_answers_over_http() {
        let base = stand_in();
        let found = discover(&base).unwrap();
        assert_eq!(
            (found.place, found.models.as_slice()),
            (Place::Settings, &["qwen3:8b".to_string()][..])
        );
        let answer = Ollama::found(&found, "qwen3:8b")
            .chat(&hello(), &[json!({"type": "function"})])
            .unwrap();
        assert_eq!(answer["content"], "Ahoj, čo vieš?");
        assert_eq!(answer["tools"], 1);
        // Ollama's own error is passed on in its words.
        let error = Ollama::new(&base, "missing")
            .chat(&hello(), &[])
            .unwrap_err();
        assert!(error.to_string().contains("try pulling it"), "{error}");
        // Nobody at home.
        let error = Ollama::new("http://127.0.0.1:9", "qwen3:8b")
            .chat(&hello(), &[])
            .unwrap_err();
        assert!(matches!(error, AssistError::Unreachable(_)));
    }

    /// The same requests carried by a relay, as they are through `wsl.exe`.
    /// Here `env` stands in for it: it runs the `curl` it is handed.
    #[cfg(unix)]
    #[test]
    fn ollama_answers_through_a_relay() {
        let base = stand_in();
        let relay = Relay {
            program: "env".into(),
            args: Vec::new(),
        };
        let answer = relay.request(&base, "/api/tags", None, 5).unwrap();
        assert_eq!(names(&answer).unwrap(), ["qwen3:8b"]);
        let ollama = Ollama::through(relay.clone(), &base, "qwen3:8b");
        let answer = ollama.chat(&hello(), &[]).unwrap();
        assert_eq!(
            answer["content"], "Ahoj, čo vieš?",
            "the body went through the pipe whole"
        );
        let error = Ollama::through(relay.clone(), &base, "missing")
            .chat(&hello(), &[])
            .unwrap_err();
        assert!(error.to_string().contains("try pulling it"), "{error}");
        // Nothing listening: curl's own words come back.
        let error = relay
            .request("http://127.0.0.1:9", "/api/tags", None, 2)
            .unwrap_err();
        assert!(matches!(error, AssistError::Unreachable(_)), "{error}");
        // No such relay program.
        let missing = Relay {
            program: "no-such-wsl".into(),
            args: Vec::new(),
        };
        assert!(models_through(&missing).is_none());
        assert!(!missing.has_ollama());
    }

    #[test]
    fn a_model_is_picked() {
        let models = vec!["gemma3:4b".to_string(), "llama3.2:latest".to_string()];
        assert_eq!(pick_model(&models, "gemma3").unwrap(), "gemma3:4b");
        assert_eq!(pick_model(&models, "").unwrap(), "llama3.2:latest");
        assert_eq!(pick_model(&models, "missing").unwrap(), "llama3.2:latest");
        assert_eq!(pick_model(&models[..1], "").unwrap(), "gemma3:4b");
        assert_eq!(pick_model(&[], ""), None);
    }
}
