# The Windows app in the Microsoft Store

Everything a Partner Center submission asks for, except what only exists once the account does. The Store signs
the package itself, which is how Windows builds get a trusted signature (#1318).

## The app in Partner Center

The Partner Center account is Borodutch Labs' company account (publisher Borodutch Labs). The name
Plaintext was taken, so the app is **Plaintext Passwords**, the App Store's name, reserved on 2026-12-16:

| | |
| --- | --- |
| Store ID | 9NRSHDRP3R65, https://apps.microsoft.com/detail/9NRSHDRP3R65 |
| Package/Identity/Name | `BorodutchLabs.PlaintextPasswords` |
| Package/Identity/Publisher | `CN=0309E2C7-78C9-4669-A1C6-F6B3ADA0E3EA` |
| Package/Properties/DisplayName | `Plaintext Passwords` |
| Package/Properties/PublisherDisplayName | `Borodutch Labs` |
| Package family name | `BorodutchLabs.PlaintextPasswords_w7hmb7z1pensp` |

The package is built on a Windows PC as windows/README.md describes:

    powershell -ExecutionPolicy Bypass -File windows\build.ps1 -StoreName BorodutchLabs.PlaintextPasswords -StorePublisher "CN=0309E2C7-78C9-4669-A1C6-F6B3ADA0E3EA" -StorePublisherName "Borodutch Labs" -StoreDisplayName "Plaintext Passwords"

That writes `windows/dist/plaintext-windows-x64-store.msix`, unsigned, as version `<Plaintext.csproj Version>.0`.
Each submission needs a higher version than the last, so the Store follows the releases. A release's app folder can
also be packed as it is: unzip `plaintext-windows-<version>.zip`, set those four values and the version in its
AppxManifest.xml, and run the SDK's `makeappx pack /h SHA256 /d <folder> /p <file>.msix`. A repack of the 0.1.8
zip passed Partner Center's validation, but the 0.1.8 release lacks #1446's fix for pages running off the right edge
of wide windows, so the first submission should be a build.ps1 build that has it (0.1.8.0 from #1446's pull request,
or any later release). It replaces the repack in Submission 1's Packages page, where the repack is already marked
for removal.

The Store build has an identity of its own, so it is a different app from the test MSIX signed with `CN=Plaintext`.
Both keep their data in the same `%LOCALAPPDATA%\Plaintext`, since the manifest turns file virtualization off.

## Listing

**Name:** Plaintext Passwords. **Category:** Security (subcategory none), or Productivity if Security isn't offered.
**Price:** free (Plaintext Cloud is a subscription sold on the web; self-hosted servers cost nothing).
**Markets:** all. **Privacy policy:** https://getplaintext.org/privacy/. **Website:** https://getplaintext.org.
**Support contact:** support@borodutch.com.

**Short description:** A password manager that encrypts your vaults on your own devices, with post-quantum
cryptography, before any server sees them.

**Description:**

Plaintext is an open-source password manager that keeps your logins, passkeys, notes and files in vaults encrypted on your own devices, with post-quantum cryptography, before anything reaches a server. You can sync through Plaintext Cloud or run the server yourself, and either way the server only ever holds ciphertext.

The Windows app holds your vaults and everything in them. You can search and edit items, generate strong passwords, keep one-time codes, attach files, share a vault with family or a team, and send a single item to someone through a link that needs no account. Watchtower points out weak, reused and exposed passwords.

You unlock with your password or with Windows Hello, and Plaintext locks itself again when you step away. The Plaintext browser extension can unlock through the app, so the browser never needs your password.

Your account starts with a password and a Secret Key that never leaves your devices, which means nobody but you can open your vaults, not even the people who run the server. The same account works in every other Plaintext app, in the web app at getplaintext.org and from the command line.

Keep lists of platforms and other products out of the description: the Chrome Web Store rejected one as keyword spam.

**Features** (one per line in Partner Center):
- Vaults encrypted on your device with post-quantum cryptography
- Sync through Plaintext Cloud or a server you run yourself
- Unlock with Windows Hello
- Logins, passkeys, one-time codes, notes and files
- Shared vaults for families and teams
- Watchtower for weak, reused and exposed passwords
- Open source under the MIT license

**Search terms:** password manager, passwords, passkeys, post-quantum, encryption, self-hosted, two-factor.

**Screenshots:** 1-items.png, 2-family.png, 3-watchtower.png and 4-generator.png here, 1440×900 (the Store takes
1366×768 or larger). They come from a `build.ps1 -Screenshots` build (windows/README.md: the PC captures WinUI windows
black, so the app saves its own window), signed in to a local server with apple/mac-store-shots.sh's demo account.

## Age rating (IARC questionnaire)

App type: All other app types. The answers given on 2026-12-16: no ratings-relevant content in the package; users
**can** exchange content (shared vaults, sent items), but it isn't the app's main content, nothing is shared publicly,
there is no blocking, reporting or chat moderation, and sharing is limited to people the person invites; no online
content from elsewhere; no age-restricted products; no location sharing; **yes** to buying digital goods (the
Plaintext Cloud subscription, bought on the web through a link in the app, without loot boxes); no cash rewards; not
a browser or search engine; not news or education. That gave 3+ / Everyone (IARC 3+, PEGI 3, ESRB Everyone, USK 0),
with Brazil at 14 because users interact.

Properties: Security, privacy policy URL as above, account support details, and the declaration that the app takes
payments without the Store's commerce system.

## Submission options

- **Restricted capabilities:** each needs its own justification of at most 500 characters.
  - `runFullTrust`: "Plaintext Passwords is a WinUI 3 desktop password manager packaged as MSIX, so it runs full trust like
    other packaged desktop apps. It registers a native-messaging host so the Plaintext browser extension in Chrome,
    Edge and Firefox can unlock through it, shares its data folder with the portable build and the command line,
    types passwords into other apps with Auto-Type, and shows a notification-area icon with a global shortcut for
    Quick Access."
  - `unvirtualizedResources`: "The app keeps its encrypted vaults in %LOCALAPPDATA%\Plaintext, the folder the portable
    build and the Plaintext command line share, and registers its native-messaging host under
    HKCU\Software\...\NativeMessagingHosts, where Chrome, Edge and Firefox look for it. Both are writes outside the
    package's virtualized locations, so the manifest turns file and registry write virtualization off. Uninstalling
    leaves the vault folder, so nobody loses their data."
- **Device capability:** webcam, to scan the Emergency Kit's QR code or another device's when signing in.
- **Notes for certification** live on the app's Additional Testing Information page in Partner Center, not in the
  submission: a description of how to sign in (Sign in, Plaintext Cloud, the username, Enter Secret Key, the password,
  then Not now on the Windows Hello prompt) and three credentials, Username, Secret Key and Password. They are the
  extension's reviewer account, `extreview` (extension/store/README.md says where its details are kept), whose trial
  ends on 2026-12-23; after that it can still sign in and show its items, but can't save.
