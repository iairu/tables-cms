# TABLES Content Management System

with SSG (Static Site Generator) deployment to Vercel.

[![Build Status](https://travis-ci.org/iairu/tables-cms-ssg.svg?branch=master)](https://travis-ci.org/iairu/tables-cms-ssg)
[![Security](https://img.shields.io/badge/security-verified-blue)](https://github.com/iairu/tables-cms-ssg/security/policy)
[![License](https://img.shields.io/badge/license-GNUAGPLv3-blue)](https://github.com/iairu/tables-cms-ssg/blob/master/LICENSE)

<img src="docs/tables-banner.png" alt="TABLES CMS: a visual editor for static websites, shown in its dark and light looks" />

TABLES CMS is a fast offline-first Content Management System written in Rust, with a native editor window. It is designed to bridge the gap between desktop-based content editing and modern static site generation.

The application is a local environment for building pages from sections, writing a blog and managing structured data, with publishing to Vercel.

## Screenshots

The page is edited in place: pages and section kinds on the left, the page in the middle, the selected section's fields on the right.

![The editor with a portfolio site open: a projects page with a gallery filtered by tag](docs/screenshots/filtered-gallery.png)

The light look, with a Markdown documentation page and its table of contents:

![The editor in its light look, editing a documentation section](docs/screenshots/editor-light.png)

Publishing to Vercel reports its progress in a bar under the menu:

![The publishing bar under the menu: files and megabytes uploaded so far](docs/screenshots/publishing.png)

| Project settings | Software settings | Phone view |
| --- | --- | --- |
| ![Project settings: the Vercel project and an optional token for this site](docs/screenshots/project-settings.png) | ![Software settings: the look and the Vercel API token](docs/screenshots/software-settings.png) | ![The same page as it looks on a phone](docs/screenshots/phone.png) |

## The workspace

TABLES CMS is a visual editor for static sites. The code is a Cargo workspace
at the repository root:

| Crate | What it is |
| --- | --- |
| `crates/tables-core` | The project data model, the operations that edit it, the history of pages and articles, project files (`.tables`, a zip package) and reading of files from the earlier versions. Pure data and functions: no network, no processes. |
| `crates/tables-site` | The static site generator: a project in, HTML out. SEO is always built in (title, description, canonical address, Open Graph, structured data, language alternates, sitemap, robots), and `audit` reports what an author still has to write. |
| `crates/tables-server` | A project open for editing (history, undo, uploads, publishing to a folder) and a read-only local web server that shows the draft as the real site. |
| `crates/tables-deploy` | Sending a finished site to Vercel through its REST API: files named by SHA-1, only the missing ones uploaded, then waiting while Vercel processes the deployment. Each step is reported, and the network sits behind a trait so the tests use a stand-in. |
| `crates/tables-assist` | The assistant: a model run by Ollama on the author's computer is given the editor's operations as tools and builds or changes a site in turns. It can draw SVG pictures for the site, which are checked before they are stored. Finds Ollama whether it is installed for Windows or inside WSL. The model sits behind a trait so the tests use a scripted one. |
| `crates/tables-cli` | The `tables` command. |
| `crates/tables-app` | The editor, `tables-cms`: a native window (egui) that draws the page with its sections and lets you change them in place. |

A site's branding (colours, fonts, corner radius) is part of its settings and is written into every page as CSS custom properties, so the same sections take on the look of the site. Each section also picks its colours from that branding: as the page, soft, light, dark or accent.

A site can be more than a row of sections. A page can sit under another page: its address then starts with the parent's (`/projects/one/`) and breadcrumbs lead back through it, on the page and in the structured data. Site settings switch on a search box in the header (an index per language, loaded on first use) and fill the footer with a few words, an address and columns of links. Sections for such sites: tag columns, a gallery filtered by tag from a sidebar, a Markdown documentation page with its table of contents, the neighbouring pages and previous and next links, and a site map.

The editor lists section kinds by how often they are used, the most used first.

The editor window draws its own title bar: the header moves the window and holds the minimise, maximise and close buttons. Its look is dark or light, switched in the header and remembered for the user (`settings.json` in the configuration folder, beside the list of recent projects).

Under the header is a menu: File, Edit, View, Site, Settings and Help. Settings holds two boxes. Software settings are for every site on the computer: the look and a Vercel API token (with an optional team). Project settings are for the open site: the name of its Vercel project and, optionally, a token of its own. The site's token wins; without one the software's token is used; with neither, Publish is greyed out. Tokens are kept in the user's `settings.json` (readable by that user only), never in a project file.

Publish builds the site and sends it to Vercel as a production deployment. While it runs, a bar under the menu shows the upload (files and megabytes) and then what Vercel is doing with the deployment, and ends with the address of the site or the reason it failed. File > Export the site to a folder writes the same site to disk and sends nothing.

The macOS build is not signed with an Apple developer certificate, so the first time it is opened macOS asks for confirmation: right-click TABLES CMS in Applications and choose Open.

## The project file

A site is one file ending in `.tables`. It holds everything the site needs, so it can be copied, sent or backed up as it is.

The file is a zip archive under its own extension. Rename it to `.zip`, or hand it to any zip tool, and everything is there without the editor:

```
mimetype          application/vnd.tables-cms.project+zip
project.json      the site as it is being edited: pages, sections, blog, data tables, settings
published.json    the site as last published, once it has been
history.json      earlier states of pages and articles
uploads/          the uploaded images and files, under the names the pages use (/uploads/<name>)
```

`project.json` is plain, indented JSON: `name`, `version`, `created_at`, `updated_at` and the project under `data`. A zip that holds a `project.json` and, optionally, files under `uploads/` is a valid project, so a script can write one too. Only the names above are read; anything else in the archive is ignored and is not kept when the editor saves.

While a project is open the editor works on an unpacked copy in the user's cache folder, saves every change there at once, and writes the `.tables` file again as soon as the edits pause (and when the project is closed). If the editor is stopped before that, the next open picks the unwritten changes up. Tokens are never part of the file.

A `.tables` file dropped on the editor window is opened. Projects of the earlier versions (`.json.cms`, with an `uploads` folder beside them) still open. The editor gathers such a project into a `.tables` file of the same name the first time it is opened and leaves the earlier files as they are; `tables migrate old-project.json.cms` does the same from the command line.

## The assistant

On the right edge of the window is a chat with an assistant that can build the site for you. It shows by default; Hide in the pane, Assistant in the header or the View menu put it away and bring it back.

![The assistant pane: a request, the steps it took on the site, and its answer](docs/screenshots/assistant.png)

The assistant is a model run by [Ollama](https://ollama.com) on your own computer, so nothing you write leaves it. It works through the same operations as the editor: it can read the site, add, change, move and delete pages and sections of every kind, set the site's name, domain, languages, branding, search and footer, write the SEO title and description of each page, write blog articles, fill data tables, open the preview and export the site. Each step it takes is listed in the chat and is one step of Undo. It cannot publish by itself: it asks, and you press Publish.

The assistant can also make pictures, as SVG drawings only: ask for an icon, a logo or an illustration and it writes the SVG, stores it with the site's files and puts it on the page. A drawing is checked before it is stored: it has to be well-formed, made of shapes, paths, text and gradients, and may not hold scripts, embedded pictures or links to anything outside itself. It cannot make photographs.

Setting it up:

1. Install Ollama (for Windows, for macOS, for Linux, or inside WSL) and get a model that can call tools, for example `ollama pull qwen3`.
2. Open TABLES CMS. That is all in the usual cases; the editor finds Ollama by itself, and starts it if it is installed but not running.

How it is found, in order: the address under Settings > Software settings, the `OLLAMA_HOST` variable, then this computer. On macOS and Windows the Ollama program is also looked for where its installer puts it, since a program started from the Dock or the Start menu does not see a terminal's `PATH`.

When the editor runs on Windows and Ollama is installed only inside WSL, three ways in are tried:

1. `localhost`, which WSL forwards to Windows unless that was switched off.
2. The address of the WSL machine. This works when Ollama there listens on every interface (`OLLAMA_HOST=0.0.0.0`).
3. Through `wsl.exe` itself: each request is handed to `curl` inside WSL, which asks Ollama on WSL's own localhost. This needs no network path between Windows and WSL, so it works whatever the forwarding and firewall settings are. It needs `curl` in the WSL distribution, which Ollama's own installer already uses.

If Ollama inside WSL is not running, the editor starts `ollama serve` there. The default WSL distribution is used. The pane says which way Ollama was reached.

When the editor itself runs inside WSL and Ollama is the Windows program, the Windows side of the WSL network is tried too.

The model is chosen in the pane when Ollama has several.

### Ollama compatibility

| The editor runs on | Ollama installed | How it is reached |
| --- | --- | --- |
| Windows | for Windows | `localhost:11434`; started if installed but not running |
| Windows | only inside WSL | `localhost` forwarding, then the WSL address, then through `wsl.exe` and `curl` |
| macOS (Apple silicon and Intel) | the Ollama app or Homebrew | `localhost:11434`; started if installed but not running |
| Linux | on the same machine | `localhost:11434`; started if installed but not running |
| Linux inside WSL | for Windows | the Windows side of the WSL network |
| any | on another computer | its address under Settings > Software settings, or `OLLAMA_HOST` |

What the assistant needs from Ollama:

- A model that supports tool calling (the `tools` capability on the model's page at ollama.com), for example `qwen3`, `llama3.1` or `mistral-nemo`. A model without it can chat but cannot change the site.
- Ollama's own API: `GET /api/tags` to list the models and `POST /api/chat` with `tools`. Any Ollama version that has tool calling works (0.3 or later). Servers that only speak the OpenAI-style API are not supported.
- Small models sometimes describe a change without making it, or put content under field names a section does not have. The editor checks every section the model writes, tells the model which fields the section really has, and marks a section that ended up with no text in the chat, so a page is never reported as filled when it is not.

The paths above are covered by tests against a stand-in server. On real machines, the Windows editor has been run with Ollama; the `wsl.exe` path and the macOS build have not been tried on real hardware yet.

## Installing

Every build on `main` makes installers: an `.msi` for Windows, a `.dmg` for macOS (one for Apple silicon, one for Intel), and a `.deb` and an `.AppImage` for Linux. Each build is published on the [releases page](https://github.com/iairu/tables-cms/releases) as a pre-release named `build-<number>`, and a tag `v<version>` publishes a full release. The installer adds TABLES CMS to the Start menu with its icon.

`.tables` files open in the editor when double-clicked:

- Windows: the `.msi` registers the file type. A copy run without the installer registers itself for the current user the first time it starts.
- Linux: the `.deb` registers the file type; an `.AppImage` or a loose program adds a menu entry, the icon and the file type for the current user the first time it starts.
- macOS: the app in the `.dmg` declares the file type, so Finder shows TABLES CMS for `.tables` files and offers it under Open With. Finder hands the file over in a way the editor does not listen to yet, so a double-click starts the editor without opening the file; open it with File > Open, or drop it on the window.

To make an installer yourself, from the root of the repository:

```
cargo install cargo-packager --locked --version 0.11.8
cargo build --release -p tables-app
cargo packager --release -p tables-app        # into target/installers
```

## Other commands

```
cargo run -p tables-cli -- new my-site.tables --name "My site"
cargo run -p tables-app -- my-site.tables          # the editor window
cargo run -p tables-cli -- info my-site.tables
cargo run -p tables-cli -- preview my-site.tables
cargo run -p tables-cli -- build my-site.tables --out dist
cargo run -p tables-cli -- check my-site.tables
cargo run -p tables-cli -- migrate old-project.json.cms
cargo test --workspace
```

## Earlier versions

TABLES CMS was first built on Electron and Gatsby, then on Tauri and Svelte. Both were removed from the repository once the Rust version took over; they remain in the git history (the last commit that holds them is the parent of the one that removed `TABLES-TAURI` and `TABLES-OLD.app`). Their project files still open, and are gathered into a `.tables` file when they are (see The project file). The rental and pedigree extensions of those versions are not part of the Rust version yet. Notes from that time are in `OLD-NOTES`.
