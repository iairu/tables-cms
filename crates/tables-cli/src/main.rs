//! The `tables` command.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context};
use clap::{Parser, Subcommand};
use tables_core::{Project, ProjectFile, PROJECT_EXTENSION};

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
    fn cli_definition_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
