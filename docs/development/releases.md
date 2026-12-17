# Release checklist

[Contributor builds](../../CONTRIBUTING.md) · [Published releases](https://github.com/surak/blablador-ios/releases)

This is the maintainer's release path. The PR test workflow runs separately.

## Coordinate versions

1. Keep `MARKETING_VERSION` in the [Xcode project](../../Blablador/Blablador.xcodeproj/project.pbxproj),
   `versionName` in [Gradle](../../android/app/build.gradle.kts) and `version` in the
   [desktop](../../desktop/Cargo.toml) and [CLI](../../cli/Cargo.toml) manifests aligned. Increment
   `CURRENT_PROJECT_VERSION` and `versionCode`. Check the lockfiles and user-facing release notes.
2. Check release inputs for the exact tag `v<version>`. The [Xbox workflow](../../.github/workflows/xbox.yml)
   reads its own [manifest](../../xbox/Cargo.toml) and offsets the Store package patch by 1,000 to distinguish
   desktop submissions. Its combined submission also looks for a Windows upload with the same base version, so
   compare both manifests before that step.
3. Verify both Mac architectures and the matching Rust targets. [embed-cli.sh](../../scripts/embed-cli.sh) can
   warn and skip an unavailable architecture. Confirm the app and bundled executables have the intended slices
   and signing identity.

## Release title and update banners

Use the tag `v<version>` and title `<version> — <four or five cheerful words about what's new>`.
For example, `3.22.0 — Your potato now texts back!`. Apple, Android and Rust desktop extract the
tagline from the release name for their banners. Check [Swift](../../Tests/BlabladorTests/TaglineTests.swift),
[Android](../../android/app/src/test/java/de/fz_juelich/blablador/UpdateTaglineTest.kt) and
[desktop](../../desktop/src/update.rs) for handling of missing titles and version prefixes.

## Build and publish

- The [Makefile](../../Makefile) runs `make release` for the Mac DMG, Mac zip and Android APK under `dist/`.
  `make mac` builds the universal Mac app. `make dmg` and `make zip` use the release app under `build/dd`.
  [make-dmg.sh](../../scripts/make-dmg.sh) draws the background and uses dmgbuild, with a temporary virtual
  environment if necessary.
- The release build verifies the app signature. Preserve the exact names `Blablador-<version>-macOS.dmg`,
  `Blablador-<version>-macOS.zip`, `Blablador-<version>-android.apk` and `SHA256SUMS.txt`. The Makefile prints
  checksums. Ensure the manifest contains the matching entries before publishing.
- Gradle builds the Android release unsigned. `make apk-sign` signs it with `apksigner` using two keys:
  - the release key `~/.config/blablador/android-release.jks` (password in the login Keychain as
    `blablador-android-release`) for Android 9 and later;
  - the old debug key `~/.android/debug.keystore` for Android 8 and as the first signer in
    [the rotation record](../../android/signing/lineage).

  The record keeps the old key from signing updates once a phone has the new one, but lets it carry over the
  installed data and the app's own permissions. `make apk-cert-check` compares the release key with
  [android/README.md](../../android/README.md). Both keys stay on the release Mac. Back them up offline,
  together with the Keychain password: a lost release key means every user has to reinstall.
- Publish a new version for changed bytes. The local overwrite guard helps protect existing installers.
  [AppUpdater](../../Blablador/Blablador/AppUpdater.swift) verifies the Mac zip by exact asset name and
  checksum line, bundle ID, newer version and matching Apple developer team. On iOS the app links to the
  release.

## Distribution after publication

- [Desktop](../../.github/workflows/desktop.yml) packages the Rust app and matching `bla` together for Windows
  and Linux x86-64/ARM64 and macOS ARM64. It also builds standalone CLI assets, including macOS x86-64, and
  updates the checksum manifest. Check that CLI archives include `README.md`, `PLUGINS.md` and the
  [CLI guides](../../cli/docs/) alongside the executable. Check both CLI archives and the bare `bla-<version>-<platform>` executables
  used by [bla update](../../cli/src/update.rs).
- Windows ARM64 uses the `windows-11-arm` runner. [Inno Setup](../../desktop/windows/blablador.iss) receives
  architecture and suffix definitions. Keep `Blablador-windows-setup.exe` and
  `Blablador-windows-arm64-setup.exe` aligned with [app.ps1](../app.ps1), [install.ps1](../install.ps1) and
  the updater. The workflow also produces a Store upload.
- The Desktop and Xbox workflows attest what they build and never replace a file already on the release. They
  rewrite `SHA256SUMS.txt` and remove its signature, so sign after they finish.
- **Sign the release last**, on the release Mac: `scripts/sign-release.sh vX.Y.Z`. It downloads every file,
  requires GitHub's attestation for each file CI built, and requires the hand-uploaded Mac and Android files
  to carry their exact release names and match the copies `make release` left in `dist/`. CI files must be
  attested by `desktop.yml` or `xbox.yml` running for the release's tag, under their own names, so builds attached
  by a manual run of a workflow are refused: publish the release to start them. Then it signs a fresh `SHA256SUMS.txt` with `~/.config/blablador/release-ed25519.pem` and uploads
  `SHA256SUMS.txt.sig`. Until then [bla update](../../cli/src/update.rs), [install.sh](../install.sh) and apt
  refuse the release. The key never goes to CI or GitHub; keep a copy somewhere safe. Its public half is pinned
  in `update.rs`, `install.sh` and `apt.yml`; add a new key there a release before it signs.
- The signing script starts the [apt workflow](../../.github/workflows/apt.yml). It checks the signature,
  packages the existing Linux builds with the packaging script from `main`, and signs the packages in its `apt`
  environment, which only `main` may use. The Xbox workflow builds a separate UWP package.
- Update [Casks/blablador.rb](https://github.com/surak/homebrew-tap/blob/main/Casks/blablador.rb) in
  `surak/homebrew-tap` with the version and the **Mac zip's** SHA-256 from the final manifest. With
  `auto_updates true` the installed app can already be current when Homebrew checks it. Check the published
  asset and receipt separately.
