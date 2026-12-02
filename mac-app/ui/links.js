// Finds web links in message text. Pure function, no DOM: the UI turns the pieces into
// elements with textContent, and the Rust side re-validates a URL before opening it.
"use strict";

(function (root) {
  const CANDIDATE = /(?:https?:\/\/|www\.)[^\s<>"'`]+/gi;
  const TRAILING = /[.,;:!?'"]+$/;
  const PAIRS = { ")": "(", "]": "[", "}": "{" };

  // Drops punctuation that belongs to the sentence, not the link. A closing bracket is
  // kept only when the link itself contains the matching opening one.
  function trim(raw) {
    let url = raw;
    for (;;) {
      const before = url;
      url = url.replace(TRAILING, "");
      const last = url.slice(-1);
      if (PAIRS[last]) {
        const opens = url.split(PAIRS[last]).length - 1;
        const closes = url.split(last).length - 1;
        if (closes > opens) url = url.slice(0, -1);
      }
      if (url === before) return url;
    }
  }

  // Returns [{ text }, { text, url }, ...]. `url` always starts with http:// or https://.
  function splitLinks(body) {
    const parts = [];
    let last = 0;
    for (const match of String(body).matchAll(CANDIDATE)) {
      const text = trim(match[0]);
      const isWww = /^www\./i.test(text);
      // "www." or "http://" with nothing after it is not a link.
      if (text.length <= (isWww ? 4 : text.indexOf("//") + 2)) continue;
      if (match.index > last) parts.push({ text: body.slice(last, match.index) });
      parts.push({ text, url: isWww ? `https://${text}` : text });
      last = match.index + text.length;
    }
    if (last < body.length) parts.push({ text: body.slice(last) });
    return parts;
  }

  const api = { splitLinks };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.Links = api;
})(typeof window !== "undefined" ? window : globalThis);
