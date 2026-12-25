# Store setup walkthrough

One-time setup to get Cosmic Comics on Google Play and the App Store from the `release` workflow, and the GitHub secrets that go with it. What the workflow does and the secret reference are in [MOBILE_RELEASE.md](MOBILE_RELEASE.md).

Button names below are as of September 2026. Apple and Google move things around, so if a label differs, look for the closest one.

**Start the two account sign-ups first**, they involve identity checks that can take days. Everything else can be done while you wait.

| | Cost | Wait |
| --- | --- | --- |
| Apple Developer Program | 99 USD / year | Minutes to a few days. Organizations also need a D-U-N-S number (free, up to 28 days). |
| Google Play developer account | 25 USD once | Identity verification, usually days. |
| Google Play production access | free | Personal accounts created after 13 Nov 2023 need a closed test with 12 testers for 14 days first (section 2.6). |
| App review (Apple, Google) | free | Usually 1 to 3 days each, longer the first time. |

An individual account shows your legal name as the seller. An organization account shows the organization but needs a D-U-N-S number and legal entity.

## 0. Prepare these first

Both stores ask for them, so gather them once:

- **A privacy policy at a public URL.** A short page is enough. It has to describe what the app really does: the library stays on the device, the Jellyfin access token is stored locally, and so on.
- **Icons and screenshots.** App Store icon 1024×1024 with no transparency, Play icon 512×512 and a 1024×500 feature graphic. Phone screenshots for both stores, and **iPad screenshots for Apple** since the app supports iPad. Take them from the simulator with `?mock=mobile` data so the library is not empty.
- **A way for reviewers to see content.** The app is empty without comic files or a Jellyfin server, and "reviewer could not test the app" is the most common rejection. Run a small demo Jellyfin server with a few public-domain books and a read-only user, and put its address and login in the review notes (Apple: *App Review Information*, Google: *App access*).
- **The Android key** from section 1.

## 1. Android signing key

No account needed, five minutes.

```bash
keytool -genkey -v -keystore upload-keystore.jks -keyalg RSA -keysize 2048 -validity 10000 -alias upload
```

It asks for a password (and the alias `upload` is what goes in `ANDROID_KEY_ALIAS`). Keep the file and password in a password manager, outside the repo. If the key is lost, people who installed from GitHub can no longer update. For Google Play you can ask Google to reset the upload key, so it is recoverable there.

Note the fingerprint, you will need it if you register the package for [Android developer verification](MOBILE_RELEASE.md#android-developer-verification):

```bash
keytool -list -v -keystore upload-keystore.jks -alias upload | grep SHA256
```

## 2. Google Play

### 2.1 Create the developer account

1. Go to [play.google.com/console/signup](https://play.google.com/console/signup) with the Google account you want to own the app.
2. Choose **Personal** or **Organization**, pay the 25 USD fee and fill in your details.
3. Complete identity verification (government ID and address, plus a phone number and email; organizations use the D-U-N-S number). Google can also ask you to confirm on an Android device through the Play Console mobile app.

You cannot publish until this is approved, so do it first.

### 2.2 Create the app

1. Play Console → **Create app**.
2. Name `Cosmic Comics`, default language, **App**, **Free** (a free app cannot become paid later), accept the declarations.

The package name `fr.nytuo.cosmiccomics` is not typed anywhere: it comes from the first bundle you upload, and Google registers it to your account then.

### 2.3 Fill in the app's dashboard tasks

The dashboard lists what must be completed before a release can go to production. Expect: privacy policy URL, *App access* (put the demo Jellyfin login from section 0), ads (none), content rating questionnaire, target audience, data safety, and the main store listing (short description, full description, icon, feature graphic, phone screenshots). Tablet screenshots are recommended.

### 2.4 Upload the first bundle by hand

Google's API only accepts draft releases on an app that has never been published, so do the first upload yourself.

1. Do section 4.1 for the three `ANDROID_KEYSTORE_*` secrets (the Play upload uses the same key).
2. Actions → **release** → *Run workflow* with `platform: android`, `publish_stores` **off**.
3. When it finishes, download the **`store-android-aab`** artifact from the run page and unzip it.
4. Play Console → your app → **Testing → Internal testing → Create new release**.
5. On the first upload Play asks to enrol in **Play App Signing**: accept. Play then signs what users download with its own key and treats yours as the upload key.
6. Upload the `.aab`, add release notes, **Save**, **Review release**, **Start rollout to Internal testing**.
7. In the *Testers* tab create an email list with your Google account, save, and open the *opt-in link* on an Android phone signed in with that account to install it.

### 2.5 Create the service account for CI

1. Open the [Google Cloud console](https://console.cloud.google.com), create a project (any name) or reuse one.
2. **APIs & Services → Library**, search **Google Play Android Developer API**, **Enable**.
3. **IAM & Admin → Service Accounts → Create service account**. Name it `github-release`. It needs no Google Cloud role. Copy its email (`github-release@<project>.iam.gserviceaccount.com`).
4. Open the service account → **Keys → Add key → Create new key → JSON**. A `.json` file downloads. This is the value of `PLAY_SERVICE_ACCOUNT_JSON`, treat it like a password.
5. Play Console → **Users and permissions → Invite new users**. Paste the service account email, then under *App permissions* add Cosmic Comics and tick the release permissions: releasing to testing tracks, and releasing to production if you will use that track. Send the invite (a service account accepts automatically).
6. Google may show a "credentials need attention" notice for a while. The permission can take from minutes to about a day to become effective, so if the first API upload gets a 403, wait and retry.

### 2.6 Get production access (personal accounts)

If your personal account was created after 13 November 2023, Google does not let you release to production until you have run a **closed test** with **at least 12 testers** opted in for **14 continuous days**. They must be 12 different Google accounts that installed the app on real devices, and Google reportedly also checks that they really used it.

1. Play Console → **Testing → Closed testing → Create track**, upload a release (the workflow can do it with `play_track: alpha`), add 12 or more testers by email list or a Google Group.
2. Share the opt-in link, and ask them to stay opted in and open the app now and then.
3. After 14 days, the dashboard offers **Apply for production access**. Answer the questions and wait for Google's review.

Organization accounts and older personal accounts skip this. Internal testing does not count towards it.

### 2.7 From then on

Run the workflow with `publish_stores` on and the track you want. `internal`, `alpha` and `beta` are released immediately. `production` is left as a **draft release**: open the Play Console, check it, and press **Send for review**.

## 3. Apple

### 3.1 Enroll in the Apple Developer Program

1. Go to [developer.apple.com/programs/enroll](https://developer.apple.com/programs/enroll) and sign in with the Apple ID you want as owner. It needs two-factor authentication.
2. Choose **Individual** (your legal name) or **Organization** (needs a D-U-N-S number and someone with legal authority). Individuals are asked to verify their identity in the Apple Developer app on an iPhone or iPad.
3. Pay the 99 USD annual fee and wait for the approval email.

### 3.2 Check that the Team ID matches the project

The Xcode project is pinned to team `U5WGLFU24B`. On [developer.apple.com/account](https://developer.apple.com/account) open **Membership details** and compare the **Team ID**. A free personal team has a Team ID too and it **cannot upload to the App Store**, so if the project was set up with one, they differ.

If they differ, replace it, commit, and continue:

```bash
sed -i '' 's/U5WGLFU24B/YOURTEAMID/g' src/src-tauri/gen/apple/cosmiccomics.xcodeproj/project.pbxproj src/src-tauri/gen/apple/project.yml
```

### 3.3 Register the bundle ID

[developer.apple.com/account](https://developer.apple.com/account) → **Certificates, Identifiers & Profiles → Identifiers → +** → **App IDs → App**. Description `Cosmic Comics`, Bundle ID **Explicit** `fr.nytuo.cosmiccomics`. Tick the **App Groups** capability. Continue and Register.

The home screen widget is a second app inside the first, and they share a folder:

1. **Identifiers → + → App Groups**: Identifier `group.fr.nytuo.cosmiccomics`.
2. **Identifiers → + → App IDs → App**: Description `Cosmic Comics Widget`, Bundle ID **Explicit** `fr.nytuo.cosmiccomics.widget`, with **App Groups** ticked.
3. Open both App IDs, press **Configure** next to **App Groups**, and choose the group.

### 3.4 Create the app in App Store Connect

[appstoreconnect.apple.com](https://appstoreconnect.apple.com) → **Apps → + → New App**.

- Platform **iOS**, name `Cosmic Comics` (must be unique on the store, up to 30 characters), primary language.
- Bundle ID: pick `fr.nytuo.cosmiccomics` from the list (it only appears after 3.3).
- SKU: any private identifier, for example `cosmiccomics`.
- User access: Full Access.

### 3.5 Create the API key

The workflow signs the app and uploads it with an App Store Connect API key, so there is no certificate or provisioning profile to manage.

1. App Store Connect → your name (top right) → **Users and Access → Integrations → App Store Connect API**. If there is no *Integrations* tab, you are not Account Holder or Admin.
2. Under **Team Keys** click **+**, name it `github-release`, access **Admin**. Admin is needed so Xcode can create the cloud-managed distribution certificate and profile.
3. Copy the **Issuer ID** (a UUID shown above the key list) and the key's **Key ID**.
4. Click **Download API Key**. The `AuthKey_<KeyID>.p8` file can be downloaded **only once**, so save it now.

### 3.6 Add the secrets and upload the first build

1. Do section 4.1 for the three `APPLE_*` secrets.
2. Actions → **release** → *Run workflow* with `platform: ios`, `publish_stores` **on**.
3. If you set up the `app-stores` environment (4.2), approve the upload job when it asks.
4. Wait 10 to 30 minutes after the job finishes: App Store Connect has to process the build. You get an email, and the build shows under **TestFlight**. If the build shows *Missing Compliance*, answer the export-compliance question there.

### 3.7 Try it in TestFlight

1. App Store Connect → **Users and Access**: make sure your own Apple ID is a user.
2. App → **TestFlight → Internal Testing → +** to create a group, add yourself and the build.
3. Install the **TestFlight** app on an iPhone and accept the invite. Internal testers need no Apple review. TestFlight builds expire after 90 days.

### 3.8 Submit for App Store review

On the app's **iOS App** version page, fill in what the store needs: description, keywords, support URL, **privacy policy URL**, category, age rating questionnaire, **App Privacy** answers, screenshots (iPhone and iPad), pricing (free) and availability. Under *App Review Information* add the demo Jellyfin server login and a short note on how to use the app. Choose the uploaded build, then **Add for Review** and **Submit to App Review**.

## 4. GitHub

### 4.1 Secrets

Repository → **Settings → Secrets and variables → Actions → New repository secret**, or from a terminal in the repo with the GitHub CLI (it reads the value from stdin, so nothing lands in your shell history):

| Secret | Where it comes from | Command |
| --- | --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Section 1, the keystore file | `base64 -i upload-keystore.jks \| gh secret set ANDROID_KEYSTORE_BASE64` |
| `ANDROID_KEYSTORE_PASSWORD` | Password you typed for `keytool` | `gh secret set ANDROID_KEYSTORE_PASSWORD` |
| `ANDROID_KEY_ALIAS` | `upload` | `gh secret set ANDROID_KEY_ALIAS --body upload` |
| `ANDROID_KEY_PASSWORD` | Only if the key password differs from the keystore password | `gh secret set ANDROID_KEY_PASSWORD` |
| `PLAY_SERVICE_ACCOUNT_JSON` | 2.5, the downloaded JSON key | `gh secret set PLAY_SERVICE_ACCOUNT_JSON < service-account.json` |
| `APPLE_API_ISSUER` | 3.5, Issuer ID | `gh secret set APPLE_API_ISSUER` |
| `APPLE_API_KEY` | 3.5, Key ID | `gh secret set APPLE_API_KEY` |
| `APPLE_API_KEY_P8` | 3.5, the `.p8` file, header and footer lines included | `gh secret set APPLE_API_KEY_P8 < AuthKey_XXXX.p8` |

`gh secret set NAME` without input prompts you to type the value. Delete the downloaded key files once they are stored somewhere safe.

### 4.2 Approval gate for store uploads (recommended)

**Settings → Environments → New environment**, name it exactly `app-stores`, tick **Required reviewers** and add yourself. The Google Play and App Store jobs then wait for your click, even after `publish_stores` was ticked.

### 4.3 Version code variable (only if needed)

If you already uploaded a build to Google Play by hand with a higher version code than the workflow run number, add a repository **variable** (not a secret) `ANDROID_VERSION_CODE_OFFSET` with the difference.

## 5. First runs

1. `platform: mobile`, `publish_stores` off. Check the draft release has the APK and both IPAs, and that the APK installs on a phone. Nothing reaches a store.
2. `platform: ios`, `publish_stores` on. Check the build appears in TestFlight (3.6).
3. Manual first Android bundle (2.4), then `platform: android`, `publish_stores` on, `play_track: internal`.
4. Once the closed test is done and production access is granted: `play_track: production`, then send it for review from the Play Console.

## 6. When something fails

| Error | Likely cause |
| --- | --- |
| Play: "Only releases with status draft may be created on draft app" | The app has never had a release. Do 2.4 and finish the dashboard tasks. |
| Play: 403 or "caller does not have permission" | Service account not invited in *Users and permissions*, wrong app selected, or permissions still propagating (wait up to a day). |
| Play: "Package not found" | The first bundle was never uploaded, or the package name differs from `fr.nytuo.cosmiccomics`. |
| Play: "Version code has already been used" | Set `ANDROID_VERSION_CODE_OFFSET` (4.3). |
| Play: not compatible with 16 KB page sizes | The library was built with an NDK older than r28. The workflow checks this and fails earlier with a clear message. |
| iOS build: "No profiles for fr.nytuo.cosmiccomics were found" or "Communication with Apple failed" | Bundle ID not registered (3.3), API key not Admin (3.5), or the Team ID differs (3.2). |
| Upload: authentication failed or 401 | Wrong Issuer ID or Key ID, or the `.p8` pasted without its `-----BEGIN` and `-----END` lines. |
| Upload: "bundle version must be higher" | That build number was already uploaded for this version. Run the workflow again, the run number moves forward. |
| Upload: "Invalid large app icon ... alpha channel" (90717) | An icon in `src-tauri/icons/ios/` has transparency. Flatten them onto an opaque background (the release job checks this before building). Re-running `tauri icon` brings the alpha channel back. |
| Upload warning: "Missing Document Configuration" (90737) | `Info.ios.plist` needs `LSSupportsOpeningDocumentsInPlace` (it is set to NO: imported files are copied into the app). |
| Upload warning: "MinimumOSVersion too low" (90068) | Apple requires iOS 15.0 or later from spring 2027. It is set to 15.0 in `tauri.ios.conf.json` and the Xcode project. |
| Apple review: "could not test the app" | No demo server or login in the review notes (section 0). |
