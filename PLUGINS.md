# Downloader plugins

A plugin teaches the desktop app to download from one site. It is a single JavaScript file. Anyone can write one, host it and keep it up to date, without a change to Cosmic Comics.

## Use plugins

Open _Downloaders_ → _Manage downloaders_. There you can:

- **add** a plugin from a catalog, from its address (`.js`) or from a file;
- **add a catalog**: the address of a list of plugins (`.json`);
- **update**, **set up**, **switch off** and **remove** the plugins you have.

Before anything is installed, the app shows the sites the plugin can reach. An update that wants to reach new sites says so.

A plugin cannot read your files, run programs, or contact a site it did not name. It does receive what you type in its settings, and could send it to those sites. Add plugins from people you trust, and only download what you have the right to.

## Write a plugin

```js
export const plugin = {
  id: 'example', // small letters, digits and dashes; never change it
  name: 'Example comics',
  version: '1.0.0',
  description: 'A page a day.',
  author: 'You',
  homepage: 'https://example.com',
  // The only sites it may reach. `*.example.com` stands for every subdomain.
  hosts: ['example.com', '*.example.com'],
  // Optional. The user fills them in; read them in `settings`.
  settings: [
    { key: 'language', label: 'Language', default: 'en' },
    { key: 'token', label: 'Access token', secret: true },
  ],
};

/** What to show first. */
export async function latest() {
  return search('');
}

/** What matches the words of the user. */
export async function search(text) {
  const page = await fetch(`https://example.com/list?${query({ q: text })}`);
  if (!page.ok) throw new Error(`The site answered ${page.status}`);
  const html = await page.text();
  return select(html, '.series a').map((link) => ({
    id: link.attributes.href,
    title: link.text,
  }));
}

/** A series and what can be downloaded of it. */
export async function details(id) {
  const html = await (await fetch(`https://example.com${id}`)).text();
  return {
    id,
    title: select(html, 'h1')[0].text,
    chapters: select(html, '.chapters a').map((link, i) => ({
      id: link.attributes.href,
      title: link.text,
      number: i + 1,
    })),
  };
}

/** The pages of a chapter. */
export async function pages(chapter) {
  const html = await (await fetch(`https://example.com${chapter}`)).text();
  return { images: select(html, '.page img').map((img) => img.attributes.src) };
}
```

The app does the rest: the screens, the downloads (four pages at a time, three tries each), the `.cbz` and the entry in the library. [mangadex.js](plugins/mangadex.js) is a complete example.

### What the functions return

| Function | Returns |
| --- | --- |
| `latest()` | a list of `{ id, title, subtitle?, cover? }` |
| `search(text)` | the same |
| `details(id)` | `{ id, title, cover?, description?, writers?, artists?, genres?, year?, status?, chapters }` |
| `pages(chapterId)` | `{ images: [address, …] }`, or `{ file: address }` for a whole book |

- A chapter is `{ id, title?, number?, volume?, language?, group?, date?, cover? }`.
- `writers`, `artists` and `genres` are lists of names. `status` is `ongoing`, `completed`, `hiatus` or `cancelled`.
- An address is a text, or `{ url, headers }` when the site wants headers such as `Referer`.
- A `file` may be a CBZ, CBR, CB7, CBT, PDF or EPUB.
- The sites that serve the pictures belong in `hosts` too. Covers in lists are shown by the app itself and do not need it.

Throw an `Error` to tell the user what went wrong: its message is shown as it is.

### What a plugin can use

The JavaScript language, and:

| | |
| --- | --- |
| `fetch(url, { method, headers, body })` | `GET` or `POST`. The answer has `ok`, `status`, `url`, `headers.get(name)`, `text()` and `json()`. |
| `select(html, css)` | the elements a CSS selector finds, as `{ text, html, attributes }` |
| `query({ q: 'a b', 'tag[]': [1, 2] })` | `q=a%20b&tag%5B%5D=1&tag%5B%5D=2` |
| `settings` | the user's settings, by `key` |
| `console.log(…)` | writes to the log of the app |

There is no page, no `window`, no `import` and no timer. Every call starts from nothing: what you keep in a variable is gone at the next one. A call may last two minutes and use 128 MB. Addresses start with `https://`, except on `localhost` and `127.0.0.1`, for your own tests.

### Try it

_Manage downloaders_ → _File_ installs your file. Choose it again after a change: it replaces the previous one and keeps the settings.

## Share it

Put the file anywhere on the web, such as a GitHub repository (use its _Raw_ address), and give people the address. To offer several plugins at once, make a catalog:

```json
{
  "name": "My plugins",
  "plugins": [
    {
      "id": "example",
      "name": "Example comics",
      "description": "A page a day.",
      "version": "1.0.0",
      "url": "example.js"
    }
  ]
}
```

`url` may be relative to the catalog. When `version` is higher than the installed one, the app offers the update, so raise it in both files.

To list a plugin in the catalog of Cosmic Comics, open a pull request that adds it to [plugins/index.json](plugins/index.json). It can stay in your own repository.
