//! Sending a built site to Vercel.
//!
//! A deployment is three steps of Vercel's REST API: ask for a deployment
//! made of files named by their SHA-1, upload the files Vercel does not have
//! yet, and wait while Vercel processes it. [`deploy`] runs them and reports
//! each step through a callback, so a window can show a progress bar.
//!
//! The network sits behind [`Transport`]. [`Vercel`] is the real one; tests
//! use their own. Nothing here runs unless the person using the software has
//! given it a token and pressed Publish.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use sha1::{Digest, Sha1};

/// What went wrong.
#[derive(Debug, thiserror::Error)]
pub enum DeployError {
    /// Vercel refused the token.
    #[error("Vercel did not accept the API token. Check it in the settings.")]
    Unauthorized,
    /// Vercel answered with an error of its own.
    #[error("Vercel: {0}")]
    Api(String),
    /// Vercel could not be reached.
    #[error("Vercel could not be reached: {0}")]
    Network(String),
    #[error("{0}")]
    Io(String),
    /// The deployment was created but did not become ready.
    #[error("Vercel could not finish the deployment ({0}).")]
    Failed(String),
    #[error("Vercel is still processing after {0} seconds. The deployment may yet finish; look at it on vercel.com.")]
    TimedOut(u64),
}

pub type Result<T> = std::result::Result<T, DeployError>;

/// Where a site goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The Vercel project, by name. It is created on the first deployment.
    pub project: String,
    /// Deploy to production (the project's domains) rather than a preview.
    pub production: bool,
}

/// How far a deployment has got.
#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// Reading the files and working out their names.
    Preparing { files: usize },
    /// Sending the files Vercel does not have yet.
    Uploading {
        done: usize,
        total: usize,
        bytes_done: u64,
        bytes_total: u64,
    },
    /// Vercel is working on the deployment; `state` is its word for where it
    /// is (`QUEUED`, `INITIALIZING`, `BUILDING`).
    Processing { state: String },
    /// The site is live at `url`.
    Ready { url: String },
}

impl Progress {
    /// A share from 0 to 1 for a progress bar. Uploading is the first four
    /// fifths; Vercel's own processing the rest.
    pub fn fraction(&self) -> f32 {
        match self {
            Progress::Preparing { .. } => 0.02,
            Progress::Uploading {
                bytes_done,
                bytes_total,
                ..
            } => {
                let share = if *bytes_total == 0 {
                    1.0
                } else {
                    *bytes_done as f32 / *bytes_total as f32
                };
                0.05 + 0.75 * share
            }
            Progress::Processing { state } => match state.as_str() {
                "QUEUED" => 0.82,
                "INITIALIZING" => 0.86,
                _ => 0.92,
            },
            Progress::Ready { .. } => 1.0,
        }
    }

    /// The step in words.
    pub fn text(&self) -> String {
        match self {
            Progress::Preparing { files } => format!("Preparing {files} files"),
            Progress::Uploading { done, total, .. } if *total == 0 => {
                let _ = done;
                "Vercel already has every file".to_string()
            }
            Progress::Uploading {
                done,
                total,
                bytes_done,
                bytes_total,
            } => format!(
                "Uploading: {done} of {total} files, {} of {}",
                size_text(*bytes_done),
                size_text(*bytes_total)
            ),
            Progress::Processing { state } => match state.as_str() {
                "QUEUED" => "Vercel: waiting in the queue".to_string(),
                "INITIALIZING" => "Vercel: starting".to_string(),
                "BUILDING" => "Vercel: processing the site".to_string(),
                other => format!("Vercel: {}", other.to_lowercase()),
            },
            Progress::Ready { url } => format!("Published at {url}"),
        }
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{} kB", bytes.div_ceil(1024))
    }
}

/// A finished deployment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub id: String,
    /// The address the site answers at, with `https://`.
    pub url: String,
}

/// The calls a deployment makes.
pub trait Transport {
    /// Stores one file under its SHA-1.
    fn upload(&self, sha: &str, bytes: &[u8]) -> Result<()>;
    /// Asks for a deployment. The answer is Vercel's JSON, error or not.
    fn create(&self, body: &Value) -> Result<Value>;
    /// The state of a deployment, as Vercel's JSON.
    fn status(&self, id: &str) -> Result<Value>;
}

/// Reads every file of a built site from a folder: path with forward
/// slashes to contents. Files whose name starts with a dot are left out;
/// they are notes of the software, not part of the site.
pub fn read_site(folder: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    fn walk(root: &Path, folder: &Path, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        let entries = fs::read_dir(folder)
            .map_err(|error| DeployError::Io(format!("{}: {error}", folder.display())))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, files)?;
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes = fs::read(&path)
                    .map_err(|error| DeployError::Io(format!("{}: {error}", path.display())))?;
                files.insert(relative, bytes);
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(folder, folder, &mut files)?;
    Ok(files)
}

/// A project name Vercel accepts, made from any text: lower case letters,
/// digits and dashes, at most 100 characters. Empty text gives `site`.
pub fn project_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            name.push(c);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
    }
    let name: String = name.trim_end_matches('-').chars().take(100).collect();
    if name.is_empty() {
        "site".to_string()
    } else {
        name
    }
}

fn sha1_hex(bytes: &[u8]) -> String {
    let digest = Sha1::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn api_error(answer: &Value) -> Option<(&str, &str)> {
    let error = answer.get("error")?;
    Some((
        error.get("code").and_then(Value::as_str).unwrap_or(""),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The request was refused."),
    ))
}

/// How a deployment waits between looks at its state.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    pub pause: Duration,
    /// How many looks before giving up.
    pub looks: u32,
}

impl Default for Patience {
    fn default() -> Self {
        Patience {
            pause: Duration::from_secs(2),
            looks: 300,
        }
    }
}

/// Deploys `files` and waits until the site is live.
pub fn deploy(
    files: &BTreeMap<String, Vec<u8>>,
    target: &Target,
    transport: &dyn Transport,
    patience: Patience,
    report: &mut dyn FnMut(Progress),
) -> Result<Deployment> {
    report(Progress::Preparing { files: files.len() });
    let named: Vec<(&String, &Vec<u8>, String)> = files
        .iter()
        .map(|(path, bytes)| (path, bytes, sha1_hex(bytes)))
        .collect();
    let list: Vec<Value> = named
        .iter()
        .map(|(path, bytes, sha)| json!({"file": path, "sha": sha, "size": bytes.len()}))
        .collect();
    let mut body = json!({
        "name": target.project,
        "project": target.project,
        "files": list,
        // The site is finished HTML: nothing to install, build or detect.
        "projectSettings": {
            "framework": null,
            "buildCommand": null,
            "installCommand": null,
            "outputDirectory": null,
        },
    });
    if target.production {
        body["target"] = json!("production");
    }

    let mut answer = transport.create(&body)?;
    if let Some(("missing_files", _)) = api_error(&answer) {
        let missing: Vec<&str> = answer["error"]["missing"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // Several paths can share one content; it is sent once.
        let mut wanted: Vec<(&str, &Vec<u8>)> = Vec::new();
        for sha in missing {
            if let Some((_, bytes, sha)) = named.iter().find(|(_, _, own)| own == sha) {
                if !wanted.iter().any(|(known, _)| *known == sha.as_str()) {
                    wanted.push((sha.as_str(), bytes));
                }
            }
        }
        let bytes_total: u64 = wanted.iter().map(|(_, bytes)| bytes.len() as u64).sum();
        let total = wanted.len();
        let mut bytes_done = 0;
        report(Progress::Uploading {
            done: 0,
            total,
            bytes_done,
            bytes_total,
        });
        for (done, (sha, bytes)) in wanted.iter().enumerate() {
            transport.upload(sha, bytes)?;
            bytes_done += bytes.len() as u64;
            report(Progress::Uploading {
                done: done + 1,
                total,
                bytes_done,
                bytes_total,
            });
        }
        answer = transport.create(&body)?;
    } else if api_error(&answer).is_none() {
        report(Progress::Uploading {
            done: 0,
            total: 0,
            bytes_done: 0,
            bytes_total: 0,
        });
    }
    if let Some((_, message)) = api_error(&answer) {
        return Err(DeployError::Api(message.to_string()));
    }

    let id = answer["id"]
        .as_str()
        .ok_or_else(|| DeployError::Api("The answer names no deployment.".into()))?
        .to_string();
    let mut last = String::new();
    for look in 0..patience.looks {
        if look > 0 {
            std::thread::sleep(patience.pause);
            answer = transport.status(&id)?;
            if let Some((_, message)) = api_error(&answer) {
                return Err(DeployError::Api(message.to_string()));
            }
        }
        let state = answer
            .get("readyState")
            .or_else(|| answer.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("QUEUED")
            .to_string();
        match state.as_str() {
            "READY" => {
                // A production deployment answers at the project's own
                // domains; the first alias is the one to show.
                let host = answer["alias"]
                    .as_array()
                    .and_then(|aliases| aliases.first())
                    .and_then(Value::as_str)
                    .filter(|_| target.production)
                    .or_else(|| answer["url"].as_str())
                    .unwrap_or("");
                let url = if host.is_empty() || host.starts_with("http") {
                    host.to_string()
                } else {
                    format!("https://{host}")
                };
                report(Progress::Ready { url: url.clone() });
                return Ok(Deployment { id, url });
            }
            "ERROR" | "CANCELED" => {
                let reason = answer["errorMessage"]
                    .as_str()
                    .map_or_else(|| state.to_lowercase(), str::to_string);
                return Err(DeployError::Failed(reason));
            }
            _ => {
                if state != last {
                    report(Progress::Processing {
                        state: state.clone(),
                    });
                    last = state;
                }
            }
        }
    }
    Err(DeployError::TimedOut(
        patience.pause.as_secs() * u64::from(patience.looks),
    ))
}

/// Vercel's REST API, with a token.
pub struct Vercel {
    token: String,
    team: String,
    base: String,
    agent: ureq::Agent,
}

impl Vercel {
    /// `team` is the id of the team the project belongs to, or empty for a
    /// personal account.
    pub fn new(token: &str, team: &str) -> Self {
        Vercel::at("https://api.vercel.com", token, team)
    }

    /// The same API at another address, for tests.
    pub fn at(base: &str, token: &str, team: &str) -> Self {
        Vercel {
            token: token.trim().to_string(),
            team: team.trim().to_string(),
            base: base.trim_end_matches('/').to_string(),
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(20))
                .timeout(Duration::from_secs(300))
                .user_agent("tables-cms")
                .build(),
        }
    }

    fn url(&self, path: &str) -> String {
        if self.team.is_empty() {
            format!("{}{path}", self.base)
        } else {
            let join = if path.contains('?') { '&' } else { '?' };
            format!("{}{path}{join}teamId={}", self.base, self.team)
        }
    }

    /// Turns an answer into JSON. Errors that carry Vercel's own JSON are
    /// handed back as JSON, so the caller can read their code.
    fn answer(result: std::result::Result<ureq::Response, ureq::Error>) -> Result<Value> {
        match result {
            Ok(response) => Ok(response.into_json().unwrap_or(Value::Null)),
            Err(ureq::Error::Status(401 | 403, _)) => Err(DeployError::Unauthorized),
            Err(ureq::Error::Status(code, response)) => {
                let body: Value = response.into_json().unwrap_or(Value::Null);
                if body.get("error").is_some() {
                    Ok(body)
                } else {
                    Err(DeployError::Api(format!("the request failed ({code}).")))
                }
            }
            Err(ureq::Error::Transport(error)) => Err(DeployError::Network(error.to_string())),
        }
    }
}

impl Transport for Vercel {
    fn upload(&self, sha: &str, bytes: &[u8]) -> Result<()> {
        let result = self
            .agent
            .post(&self.url("/v2/files"))
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Content-Type", "application/octet-stream")
            .set("x-vercel-digest", sha)
            .send_bytes(bytes);
        let answer = Self::answer(result)?;
        match api_error(&answer) {
            Some((_, message)) => Err(DeployError::Api(message.to_string())),
            None => Ok(()),
        }
    }

    fn create(&self, body: &Value) -> Result<Value> {
        let result = self
            .agent
            .post(&self.url("/v13/deployments?skipAutoDetectionConfirmation=1"))
            .set("Authorization", &format!("Bearer {}", self.token))
            .send_json(body);
        Self::answer(result)
    }

    fn status(&self, id: &str) -> Result<Value> {
        let result = self
            .agent
            .get(&self.url(&format!("/v13/deployments/{id}")))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call();
        Self::answer(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A Vercel that lives in memory.
    #[derive(Default)]
    struct Fake {
        stored: RefCell<Vec<String>>,
        creates: RefCell<Vec<Value>>,
        states: RefCell<Vec<&'static str>>,
        refuse: Option<&'static str>,
    }

    impl Transport for Fake {
        fn upload(&self, sha: &str, bytes: &[u8]) -> Result<()> {
            assert_eq!(sha, sha1_hex(bytes));
            self.stored.borrow_mut().push(sha.to_string());
            Ok(())
        }

        fn create(&self, body: &Value) -> Result<Value> {
            self.creates.borrow_mut().push(body.clone());
            if let Some(message) = self.refuse {
                return Ok(json!({"error": {"code": "forbidden", "message": message}}));
            }
            let stored = self.stored.borrow();
            let mut missing: Vec<&str> = body["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| file["sha"].as_str().unwrap())
                .filter(|sha| !stored.iter().any(|known| known == sha))
                .collect();
            missing.dedup();
            if !missing.is_empty() {
                return Ok(
                    json!({"error": {"code": "missing_files", "message": "Missing files", "missing": missing}}),
                );
            }
            Ok(json!({"id": "dpl_1", "url": "site-abc.vercel.app", "readyState": "QUEUED"}))
        }

        fn status(&self, id: &str) -> Result<Value> {
            assert_eq!(id, "dpl_1");
            let mut states = self.states.borrow_mut();
            let state = if states.is_empty() {
                "READY"
            } else {
                states.remove(0)
            };
            Ok(
                json!({"id": id, "url": "site-abc.vercel.app", "readyState": state,
                      "alias": ["site.example.com"], "errorMessage": "Out of space"}),
            )
        }
    }

    fn site() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            ("index.html".to_string(), b"<h1>Home</h1>".to_vec()),
            ("about/index.html".to_string(), b"<h1>About</h1>".to_vec()),
            ("copy.html".to_string(), b"<h1>About</h1>".to_vec()),
        ])
    }

    fn quick() -> Patience {
        Patience {
            pause: Duration::ZERO,
            looks: 10,
        }
    }

    fn target() -> Target {
        Target {
            project: "site".into(),
            production: true,
        }
    }

    #[test]
    fn uploads_what_is_missing_then_waits_until_ready() {
        let vercel = Fake {
            states: RefCell::new(vec!["INITIALIZING", "BUILDING", "BUILDING"]),
            ..Fake::default()
        };
        let mut seen = Vec::new();
        let done = deploy(&site(), &target(), &vercel, quick(), &mut |p| seen.push(p)).unwrap();
        assert_eq!(done.url, "https://site.example.com");
        assert_eq!(vercel.stored.borrow().len(), 2, "equal files are sent once");

        let creates = vercel.creates.borrow();
        assert_eq!(creates.len(), 2);
        assert_eq!(creates[0]["target"], "production");
        assert_eq!(creates[0]["projectSettings"]["framework"], Value::Null);
        assert_eq!(creates[0]["files"][0]["file"], "about/index.html");
        assert_eq!(creates[0]["files"][0]["size"], 14);

        let words: Vec<String> = seen.iter().map(Progress::text).collect();
        assert_eq!(
            words,
            [
                "Preparing 3 files",
                "Uploading: 0 of 2 files, 0 kB of 1 kB",
                "Uploading: 1 of 2 files, 1 kB of 1 kB",
                "Uploading: 2 of 2 files, 1 kB of 1 kB",
                "Vercel: waiting in the queue",
                "Vercel: starting",
                "Vercel: processing the site",
                "Published at https://site.example.com",
            ]
        );
        let shares: Vec<f32> = seen.iter().map(Progress::fraction).collect();
        assert!(
            shares.windows(2).all(|pair| pair[0] <= pair[1]),
            "the bar never goes back"
        );
        assert_eq!(shares.last(), Some(&1.0));
    }

    #[test]
    fn nothing_is_uploaded_twice_and_previews_keep_their_own_address() {
        let vercel = Fake::default();
        deploy(&site(), &target(), &vercel, quick(), &mut |_| {}).unwrap();
        let before = vercel.stored.borrow().len();
        let mut seen = Vec::new();
        let preview = Target {
            production: false,
            ..target()
        };
        let done = deploy(&site(), &preview, &vercel, quick(), &mut |p| seen.push(p)).unwrap();
        assert_eq!(vercel.stored.borrow().len(), before);
        assert_eq!(seen[1].text(), "Vercel already has every file");
        assert_eq!(done.url, "https://site-abc.vercel.app");
        assert!(vercel
            .creates
            .borrow()
            .last()
            .unwrap()
            .get("target")
            .is_none());
    }

    #[test]
    fn failures_are_told_in_words() {
        let refused = Fake {
            refuse: Some("Not allowed for this team."),
            ..Fake::default()
        };
        let error = deploy(&site(), &target(), &refused, quick(), &mut |_| {}).unwrap_err();
        assert_eq!(error.to_string(), "Vercel: Not allowed for this team.");

        let broken = Fake {
            states: RefCell::new(vec!["BUILDING", "ERROR"]),
            ..Fake::default()
        };
        let error = deploy(&site(), &target(), &broken, quick(), &mut |_| {}).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Vercel could not finish the deployment (Out of space)."
        );

        let slow = Fake {
            states: RefCell::new(vec!["BUILDING"; 20]),
            ..Fake::default()
        };
        let error = deploy(&site(), &target(), &slow, quick(), &mut |_| {}).unwrap_err();
        assert!(matches!(error, DeployError::TimedOut(_)));
    }

    #[test]
    fn reads_a_built_site_from_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("about")).unwrap();
        fs::write(folder.path().join("index.html"), "home").unwrap();
        fs::write(folder.path().join("about/index.html"), "about").unwrap();
        fs::write(folder.path().join(".tables-manifest.json"), "[]").unwrap();
        let files = read_site(folder.path()).unwrap();
        let paths: Vec<&str> = files.keys().map(String::as_str).collect();
        assert_eq!(paths, ["about/index.html", "index.html"]);
        assert!(read_site(&folder.path().join("missing")).is_err());
    }

    #[test]
    fn project_names_and_digests() {
        assert_eq!(project_name("Ľuba Struková"), "uba-strukov");
        assert_eq!(project_name("  StrukShow.com "), "strukshow-com");
        assert_eq!(project_name("***"), "site");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        let team = Vercel::new(" token ", "team_1");
        assert_eq!(
            team.url("/v13/deployments?skipAutoDetectionConfirmation=1"),
            "https://api.vercel.com/v13/deployments?skipAutoDetectionConfirmation=1&teamId=team_1"
        );
        assert_eq!(
            Vercel::new("t", "").url("/v2/files"),
            "https://api.vercel.com/v2/files"
        );
    }
}
