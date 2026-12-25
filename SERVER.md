# Cosmic Comics server

Keep your comics, manga and ebooks on one machine and read them from the app (Windows, macOS, Linux, Android, iOS) or from any browser. Everyone has their own account, with their own progress, favorites, ratings, bookmarks and statistics.

- [Start it](#start-it)
- [Connect](#connect)
- [Organize your books](#organize-your-books)
- [Users](#users)
- [Other apps and e-readers](#other-apps-and-e-readers)
- [Sign in with another service](#sign-in-with-another-service)
- [Settings](#settings)
- [Reach it from outside your home](#reach-it-from-outside-your-home)
- [Backup and update](#backup-and-update)
- [Run it without Docker](#run-it-without-docker)
- [How it is built](#how-it-is-built)

## Start it

You need [Docker](https://docs.docker.com/get-docker/) and a copy of this repository.

1. In [`docker-compose.yml`](docker-compose.yml), replace `./comics` with the folder that holds your books.
2. Start the server. The first build compiles everything and takes a while.

   ```bash
   docker compose up -d
   ```

3. Read the setup code in its log.

   ```bash
   docker compose logs cosmic-comics
   ```

4. Open `http://<address of the machine>:5577`, enter the code and choose the administrator's name and password.

The code proves that you run the machine, so nobody else on the network can claim a new server. It changes at every start and is useless once an account exists.

## Connect

**From the app:** _Manage Your Libraries_ → _Cosmic Comics servers_ → _Add a server_, then enter the address and sign in. The server's books appear next to your local ones. You can add several servers.

**From a browser:** open the server's address. It is the same interface, without what only makes sense on a device: local folders, downloaders, sync between devices, AI features and offline reading.

In the app, _Download for offline_ keeps a book or a whole series on the device. What you read offline reaches the server when it is back.

Rematching, editing and refreshing metadata work on server books exactly as on local ones. Libraries, users and API keys are under _Manage the server_, in the app and in the browser.

Pages are read (for dialogue search) by the app or the browser, and the server keeps the text. The server can also do it ahead of time: see [Panels and text in advance](#panels-and-text-in-advance). To translate, add a LibreTranslate address or a DeepL key to the API keys: the sentences you translate are then sent to that service.

## Organize your books

One folder per series is all the server needs:

```text
comics/
├── Saga/
│   ├── Saga 01.cbz
│   └── Saga 02.cbz
└── Berserk/
    ├── Volume 1/          a folder of images is a book too
    └── Volume 2.cbr
```

- Formats: `CBZ`, `CBR`, `CB7`, `CBT`, `ZIP`, `RAR`, `7z`, `TAR`, `PDF`, `EPUB` and folders of images.
- New series are matched with the metadata providers. A library set to _Force local only_ never contacts them.
- The server scans when it starts, when a folder changes, every hour, or when you ask for it. Change or turn off the automatic scans in _Manage the server_ → _Libraries_. Folders on a network drive often do not tell when they change: keep the regular scans for those.
- It does not write to your books, except when an administrator removes duplicates or repeated pages. The files taken away then wait 30 days in the `trash` folder of its data. A file that disappears is hidden, and comes back with everyone's progress if the file does. The same goes for a file you move.

## Users

| | Reads | Edits, rematches and removes books | Manages libraries, users and keys |
| --- | --- | --- | --- |
| User | the libraries you choose | no | no |
| User who can edit | the libraries you choose | yes | no |
| Administrator | everything | yes | yes |

Removing a book takes it out of the library. Its file stays.

## Panels and text in advance

_Manage the server_ → _Pages_ makes the server go through the books after each scan, so that guided reading and dialogue search are ready before anyone opens them. Both are off at first. The work is done one page at a time, goes on where it stopped after a restart, and starts over for a file that was replaced.

- **Panels** are found by following the gutters, or with the AI model, which you choose and download on the same screen. The AI model does better on unusual layouts, takes much longer (about a second a page on a fast processor) and needs about 1.5 GB of memory. On a page where it sees no panel, the page is read whole. The choice also applies to pages nobody prepared.
- **Text** is read with [Tesseract](https://github.com/tesseract-ocr/tesseract), in the language you choose, which can differ per library. A device reuses this text when it reads in the same language. The Docker image has Tesseract; without Docker, install it with the data of your languages.

## Other apps and e-readers

_Manage the server_ → _Apps_ creates a key for each app, and shows the addresses to copy. A key replaces your password there. Delete it to sign that app out.

- **OPDS apps** (Panels, Moon+ Reader, KyBook and others): browse, search, and read page by page.
- **KOReader**: _Tools_ → _Progress sync_ → _Custom sync server_. Your position follows you between KOReader and Cosmic Comics.
- **Kobo**: connect the e-reader to a computer, open `.kobo/Kobo/Kobo eReader.conf`, and replace the line that starts with `api_endpoint=`. Then turn on _Send to my Kobo_ in the lists you want on it. The Kobo store does not work meanwhile: keep the old line to go back.
- **Your own scripts**: see [API.md](API.md).

E-readers need an address they can reach. Set `COSMIC_PUBLIC_URL` if the server is behind a proxy.

## Sign in with another service

Any OpenID Connect provider works, such as Authelia, Authentik, Keycloak or Google. Create a client there with this redirect address:

```text
https://comics.example.com/api/v1/auth/oidc/callback
```

Then set these variables, and restart the server:

| Variable | |
| --- | --- |
| `COSMIC_PUBLIC_URL` | The address of your server, `https://comics.example.com` |
| `COSMIC_OIDC_ISSUER` | The address of the provider, with HTTPS |
| `COSMIC_OIDC_CLIENT_ID`, `COSMIC_OIDC_CLIENT_SECRET` | From the provider |
| `COSMIC_OIDC_NAME` | Name on the button. `OpenID` by default |
| `COSMIC_OIDC_SIGNUP` | `true` opens an account to anyone the provider lets in, with every library. Off by default |

People who already have an account link it themselves in _Manage the server_ → _Account_. Accounts are never matched by name. A new password set by an administrator removes the link.

## Settings

Everything is optional, and set with environment variables.

| Variable | Default | |
| --- | --- | --- |
| `COSMIC_NAME` | `Cosmic Comics` | Name shown in the app |
| `COSMIC_LIBRARIES` | | Libraries added at the first start: `Comics=/libraries/comics;Manga=/libraries/manga` |
| `COSMIC_SCAN_INTERVAL` | `60` | Minutes between scans, until you choose in the app. `0` turns them off |
| `COSMIC_WATCH` | `true` | Scan when a folder changes, until you choose in the app |
| `COSMIC_PUBLIC_URL` | the address of each request | Address of the server, for e-readers and sign-in services |
| `COSMIC_ADMIN_USER`, `COSMIC_ADMIN_PASSWORD` | | Creates the administrator at the first start, instead of the setup code |
| `COSMIC_TRUST_PROXY` | `false` | Set to `true` behind a reverse proxy, and only then |
| `COSMIC_HOST`, `COSMIC_PORT` | `0.0.0.0`, `5577` | Address to listen on |
| `COSMIC_DATA_DIR` | `data` (`/data` in Docker) | Database, covers and page cache |
| `COSMIC_WEB_DIR` | `web` (set in Docker) | The built browser client |
| `COSMIC_PDFIUM_DIR` | the data folder (set in Docker) | Folder of the PDFium library, for PDFs |
| `COSMIC_TESSERACT` | `tesseract` | The program that reads the text of pages |
| `COSMIC_PANEL_MODEL_URL` | the project's download site | Where the AI panel model is fetched from |
| `RUST_LOG` | `warn,cosmic_server=info` | Log detail |

## Reach it from outside your home

The server speaks plain HTTP. On its own that suits a home network only: put a reverse proxy with HTTPS in front of it before opening it to the internet. With [Caddy](https://caddyserver.com/), this is the whole configuration:

```text
comics.example.com {
    reverse_proxy localhost:5577
}
```

Then set `COSMIC_TRUST_PROXY=true`, so that the limit on failed sign-ins applies to each visitor rather than to the proxy, and publish the port to the proxy only (`127.0.0.1:5577:5577`).

A private network such as WireGuard or Tailscale works too, with nothing to open.

## Backup and update

_Manage the server_ → _Backups and duplicates_ makes a backup of the library, the accounts and everyone's progress, and puts one back. Backups are in the `backups` folder of the data. They hold the passwords in encrypted form, but not the keys of apps or services: keep them private, and copy them to another machine.

To copy everything instead, covers included:

Everything the server knows is in its data folder. Stop the server before you copy it, so that the database is complete.

```bash
docker compose stop
```

```bash
docker compose cp cosmic-comics:/data ./cosmic-backup
```

To update, get the new code and rebuild. Your data stays in its volume.

```bash
git pull
```

```bash
docker compose up -d --build
```

**The log says that the data folder cannot be written:** if you changed `user:` in `docker-compose.yml`, the volume still belongs to user 1000. Use a folder that belongs to your user instead of the `cosmic-data` volume, such as `./data:/data`.

## Run it without Docker

You need [Rust](https://rustup.rs/), Node.js 22 `protoc` and, on Linux, `libssl-dev`. To read text ahead of time, also `tesseract`.

```bash
rustup target add wasm32-unknown-unknown
```

```bash
cd src && npm ci && npm run build:web
```

```bash
cd src/src-tauri && cargo build --release --package cosmic-server
```

The server is `src/src-tauri/target/release/cosmic-server`. Point `COSMIC_WEB_DIR` to `src/dist-web`. For PDFs, put the [PDFium library](https://github.com/bblanchon/pdfium-binaries/releases) of your system in `COSMIC_PDFIUM_DIR`.

To work on the browser client, start a server, then `npm run dev:web` in `src`. Requests go to `http://localhost:5577`, or to `COSMIC_SERVER` if it is set.

## How it is built

The crates are in [`src/src-tauri/crates`](src/src-tauri/crates):

| Crate | |
| --- | --- |
| `cosmic-core` | The library engine: scan, metadata providers, archives, database. The app and the server share it |
| `cosmic-protocol` | What the app and the server say to each other |
| `cosmic-client` | Talks to a server. Used by the app, and by the browser through `cosmic-web` |
| `cosmic-web` | `cosmic-client` compiled to WebAssembly |
| `cosmic-server` | Accounts, rights, scanning, pages, HTTP |

Tauri itself does not run in a browser. The browser client is the app's own React interface, with a WebAssembly module in place of the native side, and the server doing the work.

The interface calls the same commands everywhere. `src/src/lib/backend.ts` sends each one to the right place: the device, or the server that owns the book.
