# Contributing to Bloom Live Wallpaper Studio

Thanks for helping make **Bloom Studio** faster, cleaner, and more reliable!

## Quick Ways to Help
- **Star the repo** — helps more people discover a lightweight alternative to browser-based wallpaper engines.
- **Report bugs & codec edge cases** using the [Bug Report template](.github/ISSUE_TEMPLATE/bug_report.yml).
- **Suggest ideas** using the [Feature Request template](.github/ISSUE_TEMPLATE/feature_request.yml) or [Discussions](https://github.com/Bas1cVisuals/Bloom-Studio/discussions).

## Development Setup
1. Install [Rust](https://rustup.rs/) (and Visual Studio Build Tools on Windows, or GTK/WebKitGTK dev packages on Linux).
2. Clone and run checks:
   ```bash
   git clone https://github.com/Bas1cVisuals/Bloom-Studio.git
   cd Bloom-Studio
   cargo test
   cargo clippy --all-targets -- -D warnings
   ```
3. Build release:
   - Windows: `.\build.ps1 -Arch x64`
   - Linux / macOS: `cargo build --release`

## Pull Request Guidelines
- Keep changes **focused, lightweight, and dependency-minimal** — avoid bundling heavy runtimes or persistent background processes.
- Keep all unit tests green and `cargo clippy --all-targets -- -D warnings` warning-free.
- Do not commit binaries (`.exe`, `.deb`, `.dmg`) or temporary files.
