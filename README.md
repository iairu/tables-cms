# TABLES Content Management System

with SSG (Static Site Generator) deployment to Vercel.

[![Build Status](https://travis-ci.org/iairu/tables-cms-ssg.svg?branch=master)](https://travis-ci.org/iairu/tables-cms-ssg)
[![Security](https://img.shields.io/badge/security-verified-blue)](https://github.com/iairu/tables-cms-ssg/security/policy)
[![License](https://img.shields.io/badge/license-GNUAGPLv3-blue)](https://github.com/iairu/tables-cms-ssg/blob/master/LICENSE)

<img src="TABLES-OLD.app/Contents/Resources/static/assets/tables-feature-highlight-banner.png" alt="Tables CMS Feature Highlight and Logo" />

TABLES CMS is a fast offline-first, macOS-native Content Management System built on ~~Electron and Gatsby~~ Tauri and Svelte. It is designed to bridge the gap between desktop-based content editing and modern static site generation.

The application functions as a local environment for managing structured data, creating dynamic landing pages, and handling complex extensions (such as Rental management or Pedigree tracking), with seamless deployment capabilities to Vercel.

## Rust rewrite (in progress)

TABLES CMS is being rewritten in Rust as a visual editor for static sites. The
Rust code is a Cargo workspace at the repository root:

| Crate | What it is |
| --- | --- |
| `crates/tables-core` | The project data model, the operations that edit it, the history of pages and articles, project files (`.json.cms`) and reading of files from the earlier versions. Pure data and functions: no network, no processes. |
| `crates/tables-site` | The static site generator: a project in, HTML out. SEO is always built in (title, description, canonical address, Open Graph, structured data, language alternates, sitemap, robots), and `audit` reports what an author still has to write. |
| `crates/tables-server` | The local editor: its user interface and JSON API on one port, the live preview of the draft on the next. Publishing writes the site to a folder. |
| `crates/tables-cli` | The `tables` command. |

## Editing a site

```
cargo run -p tables-cli -- new my-site.json.cms --name "My site"
cargo run -p tables-cli -- serve my-site.json.cms
```

Open the editor address it prints. The preview shows the draft as a real
site and follows every change; visitors see nothing until you press Publish,
which writes the finished site to `dist/` beside the project file. Nothing is
uploaded anywhere.

## Other commands

```
cargo run -p tables-cli -- info my-site.json.cms
cargo run -p tables-cli -- build my-site.json.cms --out dist
cargo run -p tables-cli -- check my-site.json.cms
cargo run -p tables-cli -- migrate old-project.json.cms
cargo test --workspace
```

## Earlier versions

`TABLES-TAURI` (Tauri and Svelte) and `TABLES-OLD.app` (Electron and Gatsby)
stay in the repository until the Rust version covers their features.

```
cd tables-cms/TABLES-TAURI
npm install
npm run tauri:dev
```
