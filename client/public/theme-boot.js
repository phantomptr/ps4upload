/*
 * Theme before the first paint: plain ES5, loaded as a classic script in <head>, before the
 * stylesheet. Without it the page painted the dark default until the bundle ran and applied a
 * light theme, a dark flash on every start. state/settings.ts owns the real logic; this only
 * copies its saved choice (the "theme" of "ps4upload.settings.v1") onto <html> early, with
 * "system" asking the device. Dark is the attribute-less default.
 */
(function (w, d) {
  "use strict";
  try {
    var raw = w.localStorage.getItem("ps4upload.settings.v1");
    var t = raw ? JSON.parse(raw).theme : null;
    if (t === "system") {
      t = w.matchMedia && w.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
    }
    if (t === "light" || t === "peach" || t === "oled") d.documentElement.setAttribute("data-theme", t);
  } catch (e) {
    // No storage (private mode, blocked) or a broken value: the dark default.
  }
})(window, document);
