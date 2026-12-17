# F-Droid

`com.borodutch.plaintext.yml` is the app's build recipe for F-Droid, submitted as `metadata/com.borodutch.plaintext.yml`
in a merge request to gitlab.com/fdroid/fdroiddata. Once it is in, fdroiddata's copy is the one that counts, and
F-Droid's bot adds each release to it.

- **Each release:** F-Droid's `checkupdates` sees the new `v*` tag and reads the version from
  `android/version.properties` at that tag. It then builds the `foss` flavor from source with `android/build.sh`
  (`TASK=assembleFossRelease`) on its Debian build server.
- **Our signature:** before shipping, F-Droid compares its unsigned build with our signed APK at `Binaries:` (the
  release's `plaintext-android-<version>.apk`). If the two match apart from the signature, it ships ours, so people can
  move between F-Droid and the APK from the release without reinstalling. If they don't match, that version doesn't
  ship at all. So the release's APK comes from `android/release-apk.sh`. It builds the tag's commit in the same image
  fdroiddata uses, then signs the result with the release key (`AllowedAPKSigningKeys` is its certificate's SHA-256).
  A build made on macOS won't match.
- **The listing:** F-Droid takes it from `fastlane/metadata/android/en-US/` at the repo root, which reuses the
  Google Play listing's text and screenshots.
- **Before a submission:** replace `COMMIT` with the full hash the release tag points to, and set the version fields
  to that release's. The recipe's Rust, cargo-ndk and NDK must stay the ones `android/release-apk.sh` uses. That script
  also selects openjdk-21, which the recipe leaves to the build server; if F-Droid's server defaults to another JDK
  and its build stops matching, add the same install to `sudo:`.

To build the recipe the way fdroiddata's CI does, use its `buildserver-trixie` image:
- put the recipe in a `metadata/` folder next to a `config.yml` that holds `---`;
- install sudo and openjdk-21, then run `fdroid build --verbose --test --refresh-scanner --on-server --no-tarball
  com.borodutch.plaintext:<versionCode>` as root, following the `fdroid build` job in fdroiddata's `.gitlab-ci.yml`.

It checks its build against the APK at `Binaries:` itself. To compare two APKs by hand, run
`apksigcopier compare plaintext-android-<version>.apk --unsigned app-foss-release-unsigned.apk`.
