# Code Signing

## Purpose

This project ships unsigned portable builds by default, including USB releases. Code signing is optional. It can reduce SmartScreen and Gatekeeper warnings when distributing builds to other machines.

## Current repository support

- The Tauri application (`src-tauri/`) is the only runtime. Electron and electron-builder, which the earlier signing setup relied on, were removed (see `docs/DECISIONS.md`, 2026-12-19).
- Tauri bundling is disabled in `src-tauri/tauri.conf.json` (`bundle.active: false`) and no signing identity, certificate or notarization setting is configured. `pnpm tauri:build:raw` produces an unsigned executable.
- The macOS hardened-runtime entitlements that electron-builder used were removed with it. A signed macOS build needs entitlements chosen for Tauri, not the Electron ones.
- The Tauri USB package script is in progress (PR #573). Signing is not part of it.

## Enabling signing later

Tauri supports Windows signing and macOS signing plus notarization through its bundler configuration; see the Tauri distribution documentation for the exact keys. Enabling it needs its own change that:

1. turns bundling on and adds the platform signing settings to `src-tauri/tauri.conf.json`;
2. supplies credentials from CI secrets or a platform keychain, never from the repository;
3. adds the verification steps below to the release checklist.

On Windows, an EV certificate gives immediate SmartScreen trust; Azure Trusted Signing or a standard certificate works but needs SmartScreen reputation to warm up.

## Verification checklist for signed releases

- Windows: verify the packaged executable shows a valid signature in file properties and does not trigger SmartScreen on a fresh test machine
- macOS: run `codesign --verify --deep --strict <App>.app`
- macOS: run `spctl --assess --type execute <App>.app`
- macOS: confirm the notarized app launches on a clean machine without a Gatekeeper bypass flow

## Credential handling

- Never commit certificates, API keys, or passwords to the repository
- Store signing credentials in CI secrets or platform keychains only
- Keep local signing material outside the project directory
