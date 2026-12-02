"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { splitLinks } = require("./links.js");

const urls = (s) => splitLinks(s).filter((p) => p.url).map((p) => p.url);

test("plain text has no links", () => {
  assert.deepEqual(splitLinks("hello"), [{ text: "hello" }]);
  assert.deepEqual(splitLinks(""), []);
});

test("finds http and https links and keeps surrounding text", () => {
  assert.deepEqual(splitLinks("Pay at https://pay.example.com/o?id=7 now"), [
    { text: "Pay at " },
    { text: "https://pay.example.com/o?id=7", url: "https://pay.example.com/o?id=7" },
    { text: " now" },
  ]);
});

test("www links get https", () => {
  assert.deepEqual(urls("see www.bellissimo.uz/menu"), ["https://www.bellissimo.uz/menu"]);
});

test("trailing sentence punctuation is not part of the link", () => {
  assert.deepEqual(urls("Open https://a.example/x."), ["https://a.example/x"]);
  assert.deepEqual(urls("(see https://a.example/x), ok"), ["https://a.example/x"]);
  assert.deepEqual(urls("Really? https://a.example/x?!"), ["https://a.example/x"]);
});

test("balanced brackets inside a link are kept", () => {
  assert.deepEqual(urls("https://en.example.org/wiki/Pizza_(food)"), ["https://en.example.org/wiki/Pizza_(food)"]);
});

test("other schemes and bare words are not links", () => {
  assert.deepEqual(urls("javascript:alert(1) file:///etc/passwd ftp://x.example data:text/html,hi"), []);
  assert.deepEqual(urls("https:// and www. alone"), []);
  assert.deepEqual(urls("example.com"), []);
});

test("several links and text round-trip exactly", () => {
  const body = "A https://a.example B www.b.example, C";
  assert.equal(splitLinks(body).map((p) => p.text).join(""), body.replace(/,/, ",")); // text preserved
  assert.deepEqual(urls(body), ["https://a.example", "https://www.b.example"]);
});

test("HTML in the text stays text", () => {
  const parts = splitLinks('<a href="https://x.example">hi</a>');
  assert.equal(parts.map((p) => p.text).join(""), '<a href="https://x.example">hi</a>');
});
