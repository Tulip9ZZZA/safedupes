# ADR 0001: Desktop UI framework

- Status: Accepted
- Date: 2026-12-18
- Deciders: SafeDupes v2 engineering

## Context

SafeDupes v2 must ship as a single native binary per OS, run comfortably on
old low-RAM laptops (target under 80 MB idle RAM), and still offer a rich
review UI: image thumbnails, side-by-side similar-image review, progress
with cancel, and quarantine/restore workflows. The candidate frameworks were
pure-Rust `egui`/`eframe` and `Tauri` (web view in a Rust shell).

## Decision

Use pure-Rust `egui`/`eframe` (glow renderer) for `safedupes-app`.

## Reasons

1. Binary size and RAM: egui renders through one GPU or software path with
   no embedded browser process. A Tauri build carries a system web view
   (or a bundled one), which costs tens of MB of RAM at idle and breaks the
   low-RAM target on old laptops.
2. Packaging: eframe compiles into the same binary as the app; Tauri adds a
   Node-based build system, WebView2/Linux WebKitGTK runtime variance, and
   cross-compilation friction for the Windows target.
3. The media preview requirement is served by the `image` crate decoding
   thumbnails to RGBA textures, which egui displays directly. Rich OS-native
   media preview (video players, system Quick Look) is not required by the
   product brief; images, text and hex previews are.
4. Determinism: no DOM/CSS layer means no layout drift between platforms,
   which matters for a review-first safety UI.

## Consequences

- The GUI thread pool stays tiny; scanning and hashing run on background
  threads with progress snapshots (see `Progress` in `safedupes-core`).
- If a future need proves impossible in egui without heavy bloat (for
  example embedded video scrubbing), revisit this ADR with a spike; the
  app consumes `safedupes-core` through its public interface only, so the
  core is unaffected.
- Folder picking uses the XDG desktop portal via `rfd` (no GTK dependency)
  with a text field fallback baked into the UI.
