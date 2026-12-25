// What a plugin can use, next to the JavaScript language itself.
((send, select, log) => {
  delete globalThis.__send;
  delete globalThis.__select;
  delete globalThis.__log;

  globalThis.fetch = async (url, { method = 'GET', headers = {}, body } = {}) => {
    const answer = JSON.parse(
      send(JSON.stringify({ url: String(url), method, headers, body }))
    );
    if (answer.error) throw new Error(answer.error);
    return {
      url: answer.url,
      status: answer.status,
      ok: answer.status >= 200 && answer.status < 300,
      headers: { get: (name) => answer.headers[name.toLowerCase()] ?? null },
      text: async () => answer.body,
      json: async () => JSON.parse(answer.body),
    };
  };

  /** `{ a: 1, 'b[]': [2, 3] }` as `a=1&b[]=2&b[]=3`, encoded. */
  globalThis.query = (params) =>
    Object.entries(params)
      .filter(([, value]) => value !== undefined && value !== null)
      .flatMap(([key, value]) =>
        [value].flat().map((v) => `${encodeURIComponent(key)}=${encodeURIComponent(v)}`)
      )
      .join('&');

  /** Elements a CSS selector finds: `{ text, html, attributes }`. */
  globalThis.select = (html, css) => {
    const answer = JSON.parse(select(String(html), String(css)));
    if (answer.error) throw new Error(answer.error);
    return answer.found;
  };

  const print = (...values) =>
    log(values.map((v) => (typeof v === 'string' ? v : JSON.stringify(v))).join(' '));
  globalThis.console = { log: print, info: print, warn: print, error: print };
})(__send, __select, __log);
