// MangaDex, for Cosmic Comics. How plugins work: PLUGINS.md.

const API = "https://api.mangadex.org";
const PARTS = ["cover_art", "author", "artist"];

export const plugin = {
  id: "mangadex",
  name: "MangaDex",
  version: "1.0.0",
  description: "Manga translated by fans, in many languages.",
  author: "Cosmic Comics",
  homepage: "https://mangadex.org",
  hosts: ["api.mangadex.org", "*.mangadex.network", "*.mangadex.org"],
  settings: [
    {
      key: "languages",
      label: "Languages of the chapters, like: en, fr, pt-br",
      default: "en",
    },
  ],
};

const languages = () =>
  settings.languages
    .split(",")
    .map((l) => l.trim())
    .filter(Boolean);

const local = (texts) =>
  texts?.[languages()[0]] ?? texts?.en ?? Object.values(texts ?? {})[0] ?? "";

async function get(path, params) {
  const response = await fetch(`${API}${path}?${query(params)}`);
  if (!response.ok) throw new Error(`MangaDex answered ${response.status}`);
  return response.json();
}

function series({ id, attributes, relationships = [] }) {
  const named = (type) =>
    relationships
      .filter((r) => r.type === type && r.attributes?.name)
      .map((r) => r.attributes.name);
  const cover = relationships.find((r) => r.type === "cover_art")?.attributes
    ?.fileName;
  return {
    id,
    title: local(attributes.title),
    subtitle: [attributes.year, attributes.status].filter(Boolean).join(" · "),
    cover:
      cover && `https://uploads.mangadex.org/covers/${id}/${cover}.256.jpg`,
    description: local(attributes.description),
    writers: named("author"),
    artists: named("artist"),
    genres: (attributes.tags ?? []).map((t) => local(t.attributes.name)),
    year: attributes.year,
    status: attributes.status,
  };
}

export async function latest() {
  const { data } = await get("/manga", {
    limit: 24,
    "includes[]": PARTS,
    "contentRating[]": ["safe", "suggestive"],
    "availableTranslatedLanguage[]": languages(),
    "order[latestUploadedChapter]": "desc",
  });
  return data.map(series);
}

export async function search(text) {
  const { data } = await get("/manga", {
    title: text,
    limit: 24,
    "includes[]": PARTS,
    "contentRating[]": ["safe", "suggestive", "erotica"],
    "order[relevance]": "desc",
  });
  return data.map(series);
}

export async function details(id) {
  const { data } = await get(`/manga/${id}`, { "includes[]": PARTS });
  const chapters = [];
  for (let offset = 0; ; offset += 100) {
    const page = await get(`/manga/${id}/feed`, {
      "translatedLanguage[]": languages(),
      limit: 100,
      offset,
      "order[chapter]": "asc",
      "includes[]": "scanlation_group",
    });
    for (const { id, attributes: a, relationships = [] } of page.data) {
      // Read on the publisher's own site.
      if (a.externalUrl || a.pages === 0) continue;
      const group = relationships.find((r) => r.type === "scanlation_group");
      chapters.push({
        id,
        title: a.title ?? "",
        number: a.chapter ?? "",
        volume: a.volume ?? "",
        language: a.translatedLanguage,
        group: group?.attributes?.name,
        date: a.publishAt,
      });
    }
    if (page.data.length === 0 || offset + 100 >= page.total) break;
  }
  return { ...series(data), chapters };
}

export async function pages(chapter) {
  const { baseUrl, chapter: files } = await get(
    `/at-home/server/${chapter}`,
    {},
  );
  return {
    images: files.data.map((file) => `${baseUrl}/data/${files.hash}/${file}`),
  };
}
