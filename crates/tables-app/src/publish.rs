//! Publishing to Vercel from the window: the work runs beside the interface
//! and a bar above the header shows how far it has got.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, vec2, Align, Frame, Layout, Margin, RichText, Ui};
use tables_core::Project;
use tables_deploy::{deploy, read_site, Patience, Progress, Target, Transport};

use crate::inspector::small_button;
use crate::theme::{body, mono, PAL};

/// The key of the Vercel project name in a site's settings.
pub const PROJECT_KEY: &str = "vercelProject";

/// The Vercel project a site goes to: the name in its settings, or one made
/// from its domain or its name.
pub fn vercel_project(project: &Project) -> String {
    let settings = &project.settings;
    let chosen = settings
        .extra
        .get(PROJECT_KEY)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .trim();
    if !chosen.is_empty() {
        return tables_deploy::project_name(chosen);
    }
    let domain = settings.domain.trim();
    let from = if domain.is_empty() {
        settings.site_name.as_str()
    } else {
        domain.strip_prefix("www.").unwrap_or(domain)
    };
    tables_deploy::project_name(from)
}

/// Where a deployment stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub progress: Option<Progress>,
    /// The address of the site once it is live, or what went wrong.
    pub outcome: Option<Result<String, String>>,
}

/// One deployment, running or finished.
pub struct Job {
    /// The Vercel project it goes to.
    pub project: String,
    state: Arc<Mutex<State>>,
    #[cfg_attr(not(test), allow(dead_code))]
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Job {
    /// Sends the site in `folder` to Vercel on a thread of its own.
    pub fn start(
        ctx: egui::Context,
        folder: PathBuf,
        target: Target,
        transport: Box<dyn Transport + Send>,
        patience: Patience,
    ) -> Job {
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let project = target.project.clone();
        let worker = std::thread::spawn(move || {
            let set = |change: &dyn Fn(&mut State)| {
                if let Ok(mut state) = shared.lock() {
                    change(&mut state);
                }
                ctx.request_repaint();
            };
            let result = read_site(&folder).and_then(|files| {
                deploy(&files, &target, transport.as_ref(), patience, &mut |step| {
                    set(&|state| state.progress = Some(step.clone()));
                })
            });
            let outcome = match result {
                Ok(deployment) => Ok(deployment.url),
                Err(error) => Err(error.to_string()),
            };
            set(&|state| state.outcome = Some(outcome.clone()));
        });
        Job {
            project,
            state,
            worker: Some(worker),
        }
    }

    /// A deployment that stands still at one step: for pictures of the
    /// window. Nothing is sent anywhere.
    pub fn still(project: &str, progress: Progress) -> Job {
        Job {
            project: project.to_string(),
            state: Arc::new(Mutex::new(State {
                progress: Some(progress),
                outcome: None,
            })),
            worker: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        self.state().outcome.is_none()
    }

    /// Waits until the work is over.
    #[cfg(test)]
    pub fn wait(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// What the bar asks for.
#[derive(Default)]
pub struct BarAsk {
    pub dismiss: bool,
}

/// The bar above the header: what is being sent, how much of it, and what
/// Vercel is doing with it; then the address of the site, or the problem.
pub fn bar(ui: &mut Ui, job: &Job) -> BarAsk {
    let mut ask = BarAsk::default();
    let state = job.state();
    let (fraction, text, colour) = match (&state.outcome, &state.progress) {
        (Some(Ok(url)), _) => (1.0, format!("Published at {url}"), PAL.ok),
        (Some(Err(problem)), progress) => (
            progress.as_ref().map_or(0.0, Progress::fraction),
            format!("Not published. {problem}"),
            PAL.danger,
        ),
        (None, Some(progress)) => (progress.fraction(), progress.text(), PAL.text),
        (None, None) => (0.0, "Building the site".to_string(), PAL.text),
    };
    let running = state.outcome.is_none();
    egui::Panel::top("publishing")
        .exact_size(28.0)
        .frame(
            Frame::new()
                .fill(PAL.bg)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            let rect = ui.max_rect().expand2(vec2(12.0, 0.0));
            let fill = match &state.outcome {
                Some(Ok(_)) => PAL.ok,
                Some(Err(_)) => PAL.danger,
                None => PAL.accent,
            };
            let done = rect.with_max_x(rect.left() + rect.width() * fraction.clamp(0.0, 1.0));
            ui.painter()
                .rect_filled(done, 0.0, fill.gamma_multiply(0.22));
            ui.painter()
                .rect_filled(done.with_min_y(rect.bottom() - 2.0), 0.0, fill);
            ui.horizontal_centered(|ui| {
                let caption = if running {
                    "Publishing to Vercel"
                } else {
                    "Vercel"
                };
                ui.label(
                    RichText::new(caption.to_uppercase())
                        .font(mono(10.0))
                        .color(PAL.text_soft),
                );
                ui.label(
                    RichText::new(&job.project)
                        .font(mono(10.0))
                        .color(PAL.text_faint),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        ui.label(
                            RichText::new(format!("{:.0} %", fraction * 100.0))
                                .font(mono(10.5))
                                .color(PAL.text_soft),
                        );
                    } else {
                        if small_button(ui, "Dismiss").clicked() {
                            ask.dismiss = true;
                        }
                        if let Some(Ok(url)) = &state.outcome {
                            if small_button(ui, "Open the site").clicked() {
                                let _ = open::that(url);
                            }
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(text).font(body(12.0)).color(colour))
                                .truncate(),
                        );
                    });
                });
            });
        });
    if running {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
    ask
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tables_deploy::Result;

    /// A Vercel that lives in memory: it wants every file once, then
    /// processes the deployment for two looks.
    #[derive(Default)]
    pub struct Fake {
        pub uploads: Arc<Mutex<Vec<String>>>,
        pub bodies: Arc<Mutex<Vec<Value>>>,
        pub looks: Mutex<u32>,
        pub refuse: bool,
    }

    impl Transport for Fake {
        fn upload(&self, sha: &str, _bytes: &[u8]) -> Result<()> {
            self.uploads.lock().unwrap().push(sha.to_string());
            Ok(())
        }

        fn create(&self, body: &Value) -> Result<Value> {
            if self.refuse {
                return Err(tables_deploy::DeployError::Unauthorized);
            }
            self.bodies.lock().unwrap().push(body.clone());
            if self.uploads.lock().unwrap().is_empty() {
                let missing: Vec<Value> = body["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|file| file["sha"].clone())
                    .collect();
                return Ok(json!({"error": {"code": "missing_files", "missing": missing}}));
            }
            Ok(json!({"id": "dpl_1", "url": "demo.vercel.app", "readyState": "QUEUED"}))
        }

        fn status(&self, _id: &str) -> Result<Value> {
            let mut looks = self.looks.lock().unwrap();
            *looks += 1;
            let state = if *looks < 2 { "BUILDING" } else { "READY" };
            Ok(json!({"id": "dpl_1", "url": "demo.vercel.app", "readyState": state}))
        }
    }

    #[test]
    fn the_project_name_comes_from_the_settings_the_domain_or_the_name() {
        let mut project = Project::starter("Ľuba Struková");
        assert_eq!(vercel_project(&project), "uba-strukov");
        project.settings.domain = "www.lubastrukova.sk".into();
        assert_eq!(vercel_project(&project), "lubastrukova-sk");
        project
            .settings
            .extra
            .insert(PROJECT_KEY.into(), json!("Luba Site"));
        assert_eq!(vercel_project(&project), "luba-site");
    }
}
