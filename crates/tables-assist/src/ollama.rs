//! Talking to Ollama, wherever it runs on this computer.
//!
//! Ollama listens on port 11434. On Windows it can be installed as a Windows
//! program or inside WSL; the editor can itself run on Windows or inside
//! WSL. [`candidates`] lists the addresses worth trying for each of those
//! pairings, and [`discover`] takes the first that answers.

use std::process::Command;
use std::time::Duration;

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

/// The output of a short command, or nothing if it is missing or fails.
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        // No console window flashing up behind the editor.
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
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

/// The models of the Ollama at `base`, or nothing if none answers there.
pub fn models_at(base: &str) -> Option<Vec<String>> {
    let answer: Value = agent(Duration::from_millis(1200), Duration::from_secs(4))
        .get(&format!("{base}/api/tags"))
        .call()
        .ok()?
        .into_json()
        .ok()?;
    let models = answer.get("models")?.as_array()?;
    Some(
        models
            .iter()
            .filter_map(|model| model.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect(),
    )
}

/// Looks for Ollama at every candidate address.
pub fn discover(setting: &str) -> Result<Found> {
    let tried = candidates(setting);
    for (base, place) in &tried {
        if let Some(models) = models_at(base) {
            return Ok(Found {
                base: base.clone(),
                place: *place,
                models,
            });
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
    agent: ureq::Agent,
}

impl Ollama {
    pub fn new(base: &str, model: &str) -> Self {
        Ollama {
            base: base.trim_end_matches('/').to_string(),
            model: model.to_string(),
            // A local model can take minutes over a long answer.
            agent: agent(Duration::from_secs(5), Duration::from_secs(900)),
        }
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
        let response = self
            .agent
            .post(&format!("{}/api/chat", self.base))
            .send_json(body);
        let answer: Value = match response {
            Ok(response) => response
                .into_json()
                .map_err(|error| AssistError::Model(error.to_string()))?,
            Err(ureq::Error::Status(_, response)) => {
                let answer: Value = response.into_json().unwrap_or(Value::Null);
                let message = answer
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Ollama refused the request.");
                return Err(AssistError::Model(message.to_string()));
            }
            Err(error) => return Err(AssistError::Unreachable(error.to_string())),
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
