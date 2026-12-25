# Mobile releases

The `release` workflow (Actions tab → **release** → *Run workflow*) builds the desktop apps, a signed Android **APK** and iOS **IPAs** (the App Store build plus an unsigned one for sideloading), and attaches them all to one **draft** GitHub release. It can also upload to Google Play and App Store Connect.

| Input | What it does |
| --- | --- |
| `platform` | `all` = desktop + Android + iOS. `mobile`, `android`, `ios` build only those. |
| `publish_stores` | Also upload to Google Play (AAB) and App Store Connect (IPA). **Off by default**, store uploads cannot be undone. |
| `play_track` | Play track for the upload: `internal` (default), `alpha`, `beta`, `production`. `production` is left as a draft release in the Play Console, you press *Send for review*. |

Nothing is published automatically: the GitHub release stays a draft, Play `production` stays a draft, and App Store Connect builds still have to be submitted for review from App Store Connect.

The Android APK on the GitHub release needs **no secret at all** (see below). With `platform: all`, iOS is skipped with a warning while its secrets are missing, so desktop and Android releases keep working before the rest is set up. Choosing `ios`/`mobile` explicitly, or ticking `publish_stores`, fails right away when a secret is missing.

## Secrets

Add them under *Settings → Secrets and variables → Actions*. The Android keystore secrets are optional unless you publish to Google Play.

| Secret | Used for |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Optional, required for Google Play. Keystore, `base64 -i upload-keystore.jks` |
| `ANDROID_KEYSTORE_PASSWORD` | Keystore password (set together with the keystore) |
| `ANDROID_KEY_ALIAS` | Key alias, `upload` in the command below (set together with the keystore) |
| `ANDROID_KEY_PASSWORD` | Key password, only if it differs from the keystore password |
| `PLAY_SERVICE_ACCOUNT_JSON` | Full JSON of the Google Play service account (only for `publish_stores`) |
| `APPLE_API_ISSUER` | App Store Connect API *Issuer ID* |
| `APPLE_API_KEY` | App Store Connect API *Key ID* |
| `APPLE_API_KEY_P8` | Contents of the `AuthKey_<Key ID>.p8` file, header and footer lines included |

Optional repository **variable** `ANDROID_VERSION_CODE_OFFSET`: the Android version code is the workflow run number, which always increases. If you already uploaded a higher code to Google Play by hand, set this to the difference.

### Android signing

Android will not install an APK that has no signature at all, so a "no signing" APK does not exist. What changes is whose key signs it:

- **No keystore secret** (default): the workflow generates a throwaway key for the run. The APK installs fine, but every release is signed with a different key, and Android refuses to update an installed app with a differently signed one. Users have to uninstall before updating, which also removes their library. No Google Play upload in this mode.
- **With the keystore secrets**: your key signs every build, so updates install in place. Worth doing even without Google Play if people will install from GitHub.

Create a key once:

```bash
keytool -genkey -v -keystore upload-keystore.jks -keyalg RSA -keysize 2048 -validity 10000 -alias upload
base64 -i upload-keystore.jks | pbcopy   # -> ANDROID_KEYSTORE_BASE64
```

Keep the keystore somewhere safe outside the repo. With the secrets set, the APK on the GitHub release and the AAB sent to Play are signed with this same key, and the AAB is only built in that case. Play then re-signs the store build with its own app signing key, so a user cannot update a GitHub-installed APK from the Play Store build, or the other way around, without uninstalling first.

#### Android developer verification

Google is rolling out identity verification for Android apps ([FAQ](https://developer.android.com/developer-verification/guides/faq)). From 30 September 2026, apps must be registered by a verified developer to install on certified devices in Brazil, Indonesia, Singapore and Thailand, and it goes global in 2027. For now enforcement only covers Google Play and the stores Google listed: an APK downloaded from GitHub is not blocked yet, and unregistered apps can still be installed with the advanced flow or adb.

Registering ties the package name `fr.nytuo.cosmiccomics` to the SHA-256 fingerprint of a signing key, so it needs your **stable key**: a throwaway key generated per release cannot be registered. Creating the app in the Play Console registers the package for you. To register it for GitHub-only distribution, use the [Android Developer Console](https://developer.android.com/developer-verification/guides/android-developer-console) (25 USD, or a free *limited distribution* account that is capped at 20 devices).

### Google Play and App Store Connect

Creating the two developer accounts, the store listings, the service account and the API key, and where each secret comes from, is a one-time job: see [MOBILE_STORE_SETUP.md](MOBILE_STORE_SETUP.md). The short version of the constraints it works around:

- Google only accepts draft releases through the API on an app that never had one, so the **first AAB is uploaded by hand** (the workflow builds it, download the `store-android-aab` artifact).
- Personal Play accounts created after 13 November 2023 need a closed test with 12 testers for 14 days before production access.
- iOS signing is automatic through the App Store Connect API key, no `.p12` or provisioning profile.

The release gets two IPAs. `Cosmic-Comics_<version>_ios.ipa` is the App Store build: it only installs through TestFlight or the App Store. `Cosmic-Comics_<version>_ios-unsigned.ipa` is the same build with its signature and provisioning profile removed, for sideloading with AltStore, Sideloadly or TrollStore, which sign it again with your own Apple ID or certificate. Only the signed one is ever sent to App Store Connect. `src/scripts/unsigned-ipa.sh <app.xcarchive> <out.ipa>` makes the unsigned one and works locally too.

Export compliance: the app has no `ITSAppUsesNonExemptEncryption` key, so App Store Connect asks the question for each build until you add the key you are entitled to declare.

## Optional: manual approval before store uploads

The two store jobs run in the `app-stores` environment. Create it under *Settings → Environments* and add *Required reviewers*: the uploads then wait for an approval click even after `publish_stores` was ticked.

## What is built

- **Android**: `arm64-v8a` only (all current phones, and Google Play only requires 64-bit). The Rust library is built with NDK r28, whose output is 16 KB page-aligned as Google Play requires; the build fails early if a library is not. Add `--target armv7` / `x86_64` to the `tauri android build` step in `release.yml` if you need them, after checking that the Rust backend compiles for them.
- **iOS**: arm64 device build, built with the newest stable Xcode on the runner.
- Version: the same version as the desktop build. iOS drops any prerelease suffix (`1.4.0-rc.1` becomes `1.4.0`), the build number is the run number.

## Trying it

Run **release** with `platform: mobile`, `publish_stores` off. You get a draft release with the APK and IPA and nothing goes to a store. Once that works, tick `publish_stores` with `play_track: internal`.
