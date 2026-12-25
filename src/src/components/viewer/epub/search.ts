import type { Book } from 'epubjs';

export interface Found {
  cfi: string;
  before: string;
  match: string;
  after: string;
  chapter: string;
}

const CONTEXT = 60;
export const MAX_FOUND = 300;

/**
 * Lower case without accents, one character for one: positions in the result
 * are positions in the text.
 */
export function fold(text: string): string {
  let folded = '';
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 128) {
      // Any white space is a space: lines of the file break anywhere.
      folded += code <= 32 ? ' ' : text[i].toLowerCase();
    } else if (code === 0xa0) {
      folded += ' ';
    } else if (code === 0x2019 || code === 0x2018) {
      folded += "'";
    } else {
      folded += text[i].normalize('NFD')[0].toLowerCase()[0] ?? text[i];
    }
  }
  return folded;
}

/**
 * The text to search in, with one space for each run of them: files break and
 * indent their lines. `at` gives the place of each character in the original.
 */
function squeeze(text: string): { text: string; at: number[] } {
  const folded = fold(text);
  const at: number[] = [];
  let kept = '';
  for (let i = 0; i < folded.length; i++) {
    if (folded[i] === ' ' && folded[i - 1] === ' ') continue;
    kept += folded[i];
    at.push(i);
  }
  return { text: kept, at };
}

/** Every range of `root` that holds the words, even across bold or italics. */
export function findRanges(root: Node, query: string): Range[] {
  const doc = root.ownerDocument ?? (root as Document);
  const wanted = squeeze(query.trim()).text;
  if (!wanted) return [];
  const walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: { node: Text; start: number }[] = [];
  let text = '';
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const parent = node.parentElement?.localName;
    if (parent === 'script' || parent === 'style') continue;
    nodes.push({ node, start: text.length });
    text += node.data;
  }
  const { text: folded, at: places } = squeeze(text);
  const ranges: Range[] = [];
  let first = 0;
  const nodeAt = (position: number, from: number) => {
    let index = from;
    while (nodes[index + 1] && nodes[index + 1].start < position) index++;
    return index;
  };
  for (
    let hit = folded.indexOf(wanted);
    hit !== -1;
    hit = folded.indexOf(wanted, hit + wanted.length)
  ) {
    const position = places[hit];
    while (nodes[first + 1] && nodes[first + 1].start <= position) first++;
    const end = places[hit + wanted.length - 1] + 1;
    const last = nodeAt(end, first);
    const range = doc.createRange();
    range.setStart(nodes[first].node, position - nodes[first].start);
    range.setEnd(nodes[last].node, end - nodes[last].start);
    ranges.push(range);
  }
  return ranges;
}

const squash = (text: string) => text.replace(/\s+/g, ' ');

/** Words around a range, from its paragraph. */
function around(range: Range): Pick<Found, 'before' | 'match' | 'after'> {
  const block =
    (range.commonAncestorContainer.nodeType === Node.TEXT_NODE
      ? range.commonAncestorContainer.parentElement
      : (range.commonAncestorContainer as Element)
    )?.closest('p, li, blockquote, td, h1, h2, h3, h4, h5, h6, div') ?? null;
  const match = squash(range.toString());
  if (!block) return { before: '', match, after: '' };
  const side = range.cloneRange();
  side.selectNodeContents(block);
  side.setEnd(range.startContainer, range.startOffset);
  const before = squash(side.toString()).slice(-CONTEXT);
  side.selectNodeContents(block);
  side.setStart(range.endContainer, range.endOffset);
  return { before, match, after: squash(side.toString()).slice(0, CONTEXT) };
}

interface Section {
  document: Document;
  href: string;
  linear: boolean;
  load: (request: unknown) => Promise<unknown>;
  unload: () => void;
  cfiFromRange: (range: Range) => string;
}

/** Looks through the whole book, chapter by chapter. */
export async function searchBook(
  book: Book,
  query: string,
  chapterOf: (href: string) => string,
  onFound: (found: Found[]) => void,
  signal: AbortSignal
): Promise<void> {
  const sections = (book.spine as unknown as { spineItems: Section[] })
    .spineItems;
  let count = 0;
  for (const section of sections) {
    if (signal.aborted || count >= MAX_FOUND) return;
    // The chapters on screen are loaded already, and stay so.
    const loaded = !!section.document;
    try {
      if (!loaded) await section.load(book.load.bind(book));
      const body = section.document.querySelector('body') ?? section.document;
      const chapter = chapterOf(section.href);
      const found = findRanges(body, query)
        .slice(0, MAX_FOUND - count)
        .map((range) => ({
          ...around(range),
          cfi: section.cfiFromRange(range),
          chapter,
        }));
      count += found.length;
      if (found.length > 0 && !signal.aborted) onFound(found);
    } catch (e) {
      console.warn('A chapter could not be searched:', e);
    } finally {
      if (!loaded) section.unload();
    }
  }
}
