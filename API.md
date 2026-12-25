# API of the Cosmic Comics server

Everything the app does with a server is open to your own scripts and apps. Addresses below start with the address of your server, such as `http://192.168.1.10:5577`.

- [Sign in](#sign-in)
- [Errors](#errors)
- [Run a command](#run-a-command)
- [Get pages, covers and files](#get-pages-covers-and-files)
- [Follow a sign-in service](#follow-a-sign-in-service)
- [OPDS](#opds)
- [KOReader](#koreader)
- [Kobo](#kobo)
- [Commands](#commands)

## Sign in

Create a key in _Manage the server_ → _Apps_, one per app. A key has the rights of its owner, except to create keys or change how the account signs in. Send it any of these ways:

```text
Authorization: Bearer abcde-fghjk-mnpqr-stuvw
X-API-Key: abcde-fghjk-mnpqr-stuvw
Authorization: Basic base64(user name:key)
```

With `Basic`, requests that are not `GET` also need the header `X-Cosmic-Client: 1`. It stops other websites from using a password your browser remembers.

Try it:

```bash
curl -H "X-API-Key: $KEY" http://localhost:5577/api/v1/auth/me
```

`GET /api/v1/info` needs no key. It gives the server's `id`, `name`, `version` and `api_version`. This document describes version 1.

| Session | |
| --- | --- |
| `POST /api/v1/auth/login` | `{ "username", "password", "device" }` → `{ "user", "token" }`. Send the token as `Authorization: Bearer`. It ends after 90 days without use |
| `POST /api/v1/auth/logout` | Ends the session |
| `GET /api/v1/auth/me` | The account in use |

Prefer keys: deleting one signs out a single app.

## Errors

Any status from 400 has a body such as `{ "code": "not_found", "message": "Book not found" }`. The message is for people, the code for programs:

| Code | Status | |
| --- | --- | --- |
| `invalid` | 400 | The message says what to change |
| `unauthorized` | 401 | Wrong or missing key |
| `forbidden` | 403 | The account may not do this |
| `not_found` | 404 | Also what is in a library you may not see |
| `too_many_attempts` | 429 | After several wrong passwords |
| `internal` | 500 | The server's log has the details |
| `failed` | 502 | A metadata provider or a damaged book |

## Run a command

`POST /api/v1/command` with the name of a [command](#commands) and its arguments. The answer is the result, as JSON.

```bash
curl http://localhost:5577/api/v1/command \
  -H "X-API-Key: $KEY" -H "Content-Type: application/json" \
  -d '{ "command": "update_reading_progress", "args": { "bookId": "book:x1", "pageNumber": 11 } }'
```

A book looks like this, among other fields:

```json
{
  "id": "book:x1",
  "title": "Saga 1",
  "series_id": "series:y2",
  "issue_number": "1",
  "path": "/@cosmic/self/library/comics/book/x1/Saga%2001.cbz",
  "cover_url": "/@cosmic/self/cover/3f2a.jpg",
  "page_count": 44,
  "read": false,
  "reading_progress": { "last_page": 11, "page_count": 44, "percentage": 25 }
}
```

`path` and `cover_url` are virtual: the server never tells where files are. Ids and paths go back to the server as they came. Positions, favorites, ratings, bookmarks and statistics are those of the account.

## Get pages, covers and files

| Address | |
| --- | --- |
| `GET /api/v1/media/book/{id}/page/{number}` | A page, from 0. `?w=800` for a smaller one: 480, 800, 1200, 1600 or 2000 pixels wide |
| `GET /api/v1/media/book/{id}` | The file of the book, with `Range` for a part of it |
| `GET /api/v1/media/cover/{file}` | The last part of `cover_url` |

`{id}` is the id without `book:`. Answers have an `ETag`: send it back as `If-None-Match`, and what did not change costs nothing.

## Follow a sign-in service

When `oidc` in `/api/v1/info` has a name, an app can sign its user in with that service, without seeing a password:

1. `POST /api/v1/auth/oidc/begin` with `{ "app": true, "device": "My app" }` gives `{ "url", "code", "poll" }`.
2. Show the code, and open the URL in the user's browser. The browser asks to compare the codes.
3. `POST /api/v1/auth/oidc/poll` with `{ "poll" }` every few seconds. It answers `null`, then once `{ "user", "token" }`. After 10 minutes, it fails.

## OPDS

`/opds/v1` is the catalog in OPDS 1.2 with page streaming, `/opds/v2` in OPDS 2.0. `/opds` is the same as `/opds/v1`. Both have series, libraries, lists, new books, what you are reading, and search. Sign in with your user name and an app key.

## KOReader

`/koreader` speaks KOReader's own sync protocol. In KOReader, set it as the custom sync server, and sign in with your user name and an app key. A book is recognized by its content or by its file name. Its position is then the same everywhere for books made of pages.

## Kobo

`/kobo/{app key}` stands in for the store of a Kobo e-reader. It sends the books of the lists you marked _Send to my Kobo_, and keeps positions both ways. Comics arrive as fixed-layout EPUB.

## Commands

The answers have the shapes of [`cosmic-core`'s models](src/src-tauri/crates/cosmic-core/src/models) and of [`cosmic-protocol`](src/src-tauri/crates/cosmic-protocol/src). A `?` marks what can be left out.

<!-- commands -->

### Any account

| Command | Arguments | |
| --- | --- | --- |
| `get_all_books` | | Every book you may see |
| `get_book_by_id` | `bookId` | One book, or `null` |
| `search_books` | `query` | Books whose title contains the text |
| `get_books_by_series` | `seriesId` | Books of a series |
| `get_books_by_path` | `path` | Books at a virtual path |
| `get_all_series` | | Every series you may see |
| `get_series_by_id` | `seriesId` | One series, or `null` |
| `get_field_schema` | `providerId`, `itemType` | The fields a metadata provider fills in |
| `is_directory` | `path` | Whether a virtual path opens as a folder, which books made of pages do |
| `path_exists` | `path` | Whether a virtual path leads somewhere |
| `list_images_in_directory` | `path` | File names of the pages of a book |
| `get_panels` | `path`, `page`, `rtl` | Panels of a page in reading order, as shares of the page: `[{ "x", "y", "w", "h" }]`. Empty when the page is a single picture |
| `get_files_and_folders_list` | `path` | What is under a virtual path |
| `update_reading_progress` | `bookId`, `pageNumber`, `pageCount`?, `panel`?, `at`? | Saves the page reached, from 0 |
| `update_book_status_one` | `setTo`, `bookId`, `at`? | `setTo`: `read`, `reading` or `unread` |
| `update_book_status_all` | `payload` | `payload`: `{ "set_to", "title" }`, for every book of the series with this title |
| `update_series_status` | `setTo`, `seriesId` | Same, for every book of a series |
| `toggle_favorite` | `itemType`, `id` | `itemType`: `book` or `series` |
| `update_rating` | `itemType`, `id`, `rating` | From 0 to 5 |
| `get_reviews` | `item`? | Your reviews, of one `item` or all |
| `save_review` | `review` | `{ "item", "text", "spoiler", "kind", "answers", "score" }`. Without text nor answers, removes it |
| `get_bookmarks` | `bookId`? | Yours, for one book or all |
| `create_bookmark` | `bookId`, `page` | Returns the bookmark |
| `delete_bookmark` | `bookmarkId` | |
| `get_annotations` | `bookId`? | Your highlights and notes, in one book or all |
| `save_annotation` | `annotation` | Adds one, or replaces the one with this `id`: `annotation:` and a random name you choose |
| `delete_annotation` | `annotationId` | |
| `get_page_text` | `bookId`, `page` | The words found on a page and where: `{ "lang", "blocks": [{ "x", "y", "w", "h", "text" }] }`, or `null` |
| `get_text_coverage` | | The pages already read, for each book |
| `search_text` | `query` | Bubbles that say the text, in every book you may see |
| `translate_text` | `texts`, `to` | With the translation service of the server. `to` is a language like `fr` |
| `get_lists` | | Your lists, and those others share |
| `save_list` | `list` | Creates a list, or changes the one with this `id` |
| `delete_list` | `listId` | |
| `import_cbl` | `content` | Makes a list of the text of a `.cbl` file |
| `export_cbl` | `listId` | The list as the text of a `.cbl` file |
| `stats_record_session` | `session` | Adds a reading session to your statistics |
| `stats_get_overview` | `source`?, `serverId`?, `offsetMinutes`, `refresh`? | Your statistics |
| `stats_get_year` | `year`, `offsetMinutes` | What you read in a year |
| `server_stats_data` | | The sessions behind them |
| `stats_clear_history` | | Deletes your sessions |
| `get_user_config` | | Your settings of the browser client |
| `write_user_config` | `config` | |
| `server_list_keys` | | Your app keys, without the keys themselves |
| `server_create_key` | `name` | Not with an app key |
| `server_delete_key` | `keyId` | |
| `tracker_status` | | Your accounts: `[{ "service", "name", "error" }]`. Services are `anilist`, `myanimelist`, `kitsu`, `mangaupdates`, `shikimori` and `mangabaka` |
| `tracker_begin` | `service`, `client` | The page where AniList, MyAnimeList or Shikimori lets you in, for the `client` you registered there |
| `tracker_connect` | `service`, `name`, `secret` | `secret` is a token (AniList, MangaBaka), a code or the address that has it (MyAnimeList, Shikimori), or the password that goes with `name` (Kitsu, MangaUpdates). Passwords are not kept |
| `tracker_disconnect` | `service` | |
| `tracker_links` | `seriesId` | What a series is on each service: `[{ "service", "media", "title", "page", "automatic" }]` |
| `tracker_search` | `service`, `query` | `[{ "id", "title" }]` |
| `tracker_link` | `seriesId`, `service`, `found`? | Chooses what a series is on a service. `found` is an answer of `tracker_search`, or `null` not to track it |
| `tracker_send_everything` | | Sends all you have read. Returns the number of series |
| `server_get_oidc` | | The sign-in service and whether your account is linked, or `null` |
| `server_link_oidc` | | Address where you link your account. Not with an app key |
| `server_change_password` | `current`, `new` | |
| `update_fields` | `payload` | `payload`: `{ "item_type", "id", "fields" }`. Without the right to edit, only favorites, ratings and statuses |
| `get_all_scan_paths` | | Libraries you may see |
| `server_scan_status` | |  |

### Accounts that can edit

| Command | Arguments | |
| --- | --- | --- |
| `save_page_text` | `bookId`, `page`, `text` | Keeps the words a device read on a page |
| `delete_book` | `bookId` | Hides the book. Its file stays |
| `delete_series` | `seriesId` | |
| `create_manual_book` | `fields` | |
| `create_manual_series` | `fields` | |
| `insert_new_book_by_provider` | `externalId`, `providerId` | |
| `add_series_by_provider` | `name`, `path`, `providerId` | |
| `refresh_metadata` | `bookId` | Asks the provider of the book again |
| `refresh_metadata_by_provider` | `id`, `provider`, `itemType` | Asks another provider |
| `fill_blank_images` | | Looks for missing covers |
| `marvel_search_only` | `name`, `date`? | |
| `marvel_get_comics` | `name`, `date` | |
| `anilist_search_only` | `name` | |
| `googlebooks_get_comics` | `name` | |
| `openlibrary_get_comics` | `name` | |
| `metron_search_series` | `name` | |
| `metron_get_comics` | `name`, `year`? | |

### Administrators

| Command | Arguments | |
| --- | --- | --- |
| `create_scan_path` | `name`, `path`, `localOnly` | Adds a library. `localOnly` never asks the providers |
| `update_scan_path` | `scanPathId`, `name`, `path`, `localOnly` | |
| `delete_scan_path` | `scanPathId` | |
| `scan_all_libraries` | | Starts a scan |
| `server_get_scan_settings` | |  |
| `server_save_scan_settings` | `settings` | `{ "interval_minutes", "watch" }` |
| `server_get_analysis_settings` | | What is worked out ahead of readers |
| `server_save_analysis_settings` | `settings` | `{ panels, text, engine: "simple" \| "ai", language, libraries: { id: language } }` |
| `server_analysis_status` | | Progress, languages Tesseract can read, panel model |
| `server_download_panel_model` | | Fetches the AI panel model |
| `server_browse_folders` | `path`? | Folders of the machine |
| `list_backups` | | The backups kept by the server: `[{ "name", "made_at", "version", "size", "counts", "folders" }]` |
| `create_backup` | | Saves everything but books, keys and sessions to `<data>/backups` |
| `restore_backup` | `name`, `replace`, `moved` | Puts a backup back in place of everything. `replace` must be `true`. `moved` tells where folders are now: `[{ "from", "to" }]`. Returns the backup made just before |
| `delete_backup` | `name` | |
| `find_duplicates` | | Starts looking for books found twice and pages found in many books |
| `get_duplicates` | | How far the search is, and what it found |
| `remove_duplicates` | `keep`, `remove` | Moves the files of `remove` to `<data>/trash`. All must be copies of `keep`, which takes over their readers |
| `remove_repeated_pages` | `keys` | Rewrites the CBZ files that have these pages. The originals go to `<data>/trash` |
| `get_credential_definitions` | | Keys the metadata providers need |
| `get_api_credentials` | |  |
| `save_api_credentials` | `credentials` | |
| `server_list_users` | |  |
| `server_create_user` | `user` | `{ "name", "password", "role", "can_edit", "libraries" }` |
| `server_update_user` | `userId`, `user` | Same, the password only to change it |
| `server_delete_user` | `userId` | |

<!-- /commands -->
