//! The `tables` command.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context};
use clap::{Parser, Subcommand};
use tables_core::{Project, ProjectFile, PROJECT_EXTENSION};
use tables_site::seo::{self, Severity};
use tables_site::{BuildOptions, Mode};

/// TABLES CMS: a visual editor for static websites.
#[derive(Parser)]
#[command(name = "tables", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a new project file with an empty home page.
    New {
        /// Where to write the project, for example my-site.json.cms.
        path: PathBuf,
        /// The site name; the file name is used when left out.
        #[arg(long)]
        name: Option<String>,
    },
    /// Summarise a project file and report problems in it.
    Info {
        /// The project file.
        path: PathBuf,
    },
    /// Open a project in the editor: a local server with a live preview.
    Serve {
        /// The project file.
        path: PathBuf,
        /// The editor's port; the preview takes the next one.
        #[arg(long, default_value_t = 4700)]
        port: u16,
        /// The address to listen on. Keep the default unless the browser runs
        /// on another machine; the editor has no login.
        #[arg(long, default_value = "127.0.0.1")]
        host: std::net::IpAddr,
        /// Where Publish writes the site; `dist` beside the project file when left out.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Build the static site of a project into a folder.
    Build {
        /// The project file.
        path: PathBuf,
        /// The folder to write the site into.
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        /// Build the preview instead: drafts included, never indexed.
        #[arg(long)]
        preview: bool,
    },
    /// Audit a project's SEO: titles, descriptions, alternative texts, domain.
    Check {
        /// The project file.
        path: PathBuf,
        /// Fail on advice too, not only on warnings.
        #[arg(long)]
        strict: bool,
    },
    /// Rewrite a project file from an earlier version in the current format.
    Migrate {
        /// The project file to read.
        path: PathBuf,
        /// Where to write the result; the file is rewritten in place when left out.
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    match cli.command {
        Command::New { path, name } => new_project(&path, name.as_deref()),
        Command::Info { path } => info(&path),
        Command::Serve {
            path,
            port,
            host,
            out,
        } => serve(&path, host, port, out.as_deref()),
        Command::Build { path, out, preview } => build(&path, &out, preview),
        Command::Check { path, strict } => check(&path, strict),
        Command::Migrate { path, output } => migrate(&path, output.as_deref()),
    }
}

fn new_project(path: &Path, name: Option<&str>) -> anyhow::Result<ExitCode> {
    if path.exists() {
        bail!("{} already exists", path.display());
    }
    if !path.to_string_lossy().ends_with(PROJECT_EXTENSION) {
        eprintln!("note: project files usually end in {PROJECT_EXTENSION}");
    }
    let file_name = tables_core::project_file::name_from_path(path);
    let site_name = name.unwrap_or(&file_name);
    let mut file = ProjectFile::new(&file_name, Project::starter(site_name));
    file.save(path)?;
    println!("Created {}", path.display());
    Ok(ExitCode::SUCCESS)
}

fn info(path: &Path) -> anyhow::Result<ExitCode> {
    let file = ProjectFile::load(path)?;
    let project = &file.data;
    println!("Project:   {}", file.name);
    println!("Site name: {}", project.settings.site_name);
    if let Some(url) = project.settings.base_url() {
        println!("Address:   {url}");
    }
    println!("Language:  {}", project.settings.default_language());
    println!("Pages:     {}", project.pages.len());
    for page in &project.pages {
        println!(
            "  /{}  {} ({} sections)",
            page.slug,
            page.title,
            page.sections.len()
        );
    }
    println!("Groups:    {}", project.page_groups.len());
    let published = project
        .blog_articles
        .iter()
        .filter(|a| a.is_published())
        .count();
    println!(
        "Articles:  {} ({published} published)",
        project.blog_articles.len()
    );
    println!("Uploads:   {}", project.uploads.len());
    for (name, value) in &project.tables {
        if let Some(rows) = value.as_array() {
            if !rows.is_empty() {
                println!("Table {name}: {} rows", rows.len());
            }
        }
    }
    let problems = project.validate();
    if problems.is_empty() {
        println!("No problems found.");
        Ok(ExitCode::SUCCESS)
    } else {
        for problem in &problems {
            println!("problem: {problem}");
        }
        Ok(ExitCode::FAILURE)
    }
}

fn serve(
    path: &Path,
    host: std::net::IpAddr,
    port: u16,
    out: Option<&Path>,
) -> anyhow::Result<ExitCode> {
    let workspace = tables_server::Workspace::open(path, out)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let server = tables_server::Server::bind(workspace, host, port)
            .await
            .with_context(|| format!("cannot listen on {host}:{port}"))?;
        println!("Editor:  {}", server.state.editor_origin);
        println!("Preview: {}", server.state.preview_origin);
        if !host.is_loopback() {
            println!("warning: the editor has no login; anyone who can reach {host} can edit this project.");
        }
        println!("Press Ctrl+C to stop.");
        server
            .run(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(ExitCode::SUCCESS)
    })
}

fn build(path: &Path, out: &Path, preview: bool) -> anyhow::Result<ExitCode> {
    let file = ProjectFile::load(path)?;
    let problems = file.data.validate();
    if !problems.is_empty() {
        for problem in &problems {
            eprintln!("problem: {problem}");
        }
        bail!("the project has problems; fix them before building");
    }
    let mode = if preview {
        Mode::Preview
    } else {
        Mode::Publish
    };
    let site = tables_site::build(&file.data, &BuildOptions { mode, year: None });
    site.write_to(out)
        .with_context(|| format!("cannot write the site to {}", out.display()))?;

    // Uploaded files live beside the project file and are served from /uploads/.
    let uploads = path.parent().unwrap_or(Path::new(".")).join("uploads");
    let mut copied = 0;
    if uploads.is_dir() {
        copied = copy_dir(&uploads, &out.join("uploads"))
            .with_context(|| format!("cannot copy {}", uploads.display()))?;
    }
    println!(
        "Wrote {} files and {copied} uploads to {}",
        site.files.len(),
        out.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// Copies a folder and everything in it; returns how many files were copied.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut copied = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copied += copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn check(path: &Path, strict: bool) -> anyhow::Result<ExitCode> {
    let file = ProjectFile::load(path)?;
    let mut failed = false;
    for problem in file.data.validate() {
        println!("problem  {problem}");
        failed = true;
    }
    let findings = seo::audit(&file.data);
    for finding in &findings {
        let (label, fails) = match finding.severity {
            Severity::Warning => ("warning", true),
            Severity::Advice => ("advice ", strict),
        };
        failed |= fails;
        let place = if finding.path.is_empty() {
            "site"
        } else {
            &finding.path
        };
        println!("{label}  {place}: {}", finding.message);
    }
    if findings.is_empty() && !failed {
        println!("No SEO findings.");
    }
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn migrate(path: &Path, output: Option<&Path>) -> anyhow::Result<ExitCode> {
    let mut file = ProjectFile::load(path)?;
    let target = output.unwrap_or(path);
    file.save(target)
        .with_context(|| format!("while migrating {}", path.display()))?;
    println!("Wrote {} in format {}", target.display(), file.version);
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_then_info() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.json.cms");
        assert_eq!(
            new_project(&path, Some("Demo site")).unwrap(),
            ExitCode::SUCCESS
        );
        let file = ProjectFile::load(&path).unwrap();
        assert_eq!(file.name, "demo");
        assert_eq!(file.data.settings.site_name, "Demo site");
        assert!(new_project(&path, None).is_err(), "must not overwrite");
        assert_eq!(info(&path).unwrap(), ExitCode::SUCCESS);
    }

    #[test]
    fn migrate_rewrites_an_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.json.cms");
        std::fs::write(
            &old,
            r#"{"name":"old","version":"1.0.0","created_at":1,"updated_at":2,
                "data":{"pages":[{"id":1,"name":"Home","slug":"home","rows":[]}]}}"#,
        )
        .unwrap();
        let new = dir.path().join("new.json.cms");
        assert_eq!(migrate(&old, Some(&new)).unwrap(), ExitCode::SUCCESS);
        let text = std::fs::read_to_string(&new).unwrap();
        assert!(text.contains("\"title\": \"Home\""));
        assert!(text.contains("\"version\": \"2.0.0\""));
        assert!(!text.contains("\"rows\""));
    }

    #[test]
    fn build_writes_the_site_and_copies_uploads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.json.cms");
        assert_eq!(new_project(&path, Some("Demo")).unwrap(), ExitCode::SUCCESS);
        std::fs::create_dir_all(dir.path().join("uploads/nested")).unwrap();
        std::fs::write(dir.path().join("uploads/nested/a.txt"), "a").unwrap();
        let out = dir.path().join("dist");
        assert_eq!(build(&path, &out, false).unwrap(), ExitCode::SUCCESS);
        assert!(out.join("index.html").is_file());
        assert!(out.join("assets/site.css").is_file());
        assert!(out.join("robots.txt").is_file());
        assert_eq!(
            std::fs::read_to_string(out.join("uploads/nested/a.txt")).unwrap(),
            "a"
        );
    }

    #[test]
    fn build_refuses_a_project_with_slug_problems() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.json.cms");
        let mut project = Project::starter("Bad");
        project.pages.push(tables_core::Page::new("Again", "home"));
        ProjectFile::new("bad", project).save(&path).unwrap();
        assert!(build(&path, &dir.path().join("dist"), false).is_err());
    }

    #[test]
    fn check_fails_on_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.json.cms");
        assert_eq!(new_project(&path, Some("Demo")).unwrap(), ExitCode::SUCCESS);
        // A new project has no domain yet, which the audit warns about.
        assert_eq!(check(&path, false).unwrap(), ExitCode::FAILURE);
    }

    #[test]
    fn cli_definition_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
