/*
 * Boot guard: plain ES5, loaded as a classic script BEFORE the app bundle.
 *
 * An old WebView (macOS 11 / Safari, an old Android System WebView, ...) can fail to parse or run
 * the bundle, and the user is then left with a blank white window and no clue why. This file
 * must therefore stay free of any syntax newer than ES5 (no const/let, arrow functions, template
 * strings, ?. or ??): if it failed to parse it would be no better than the bundle. A test parses
 * it and runs it against a stub DOM.
 *
 * It shows a plain-DOM notice when:
 *   - a basic platform feature the app needs is missing, or
 *   - a script fails to parse/load (a SyntaxError, or a <script> that errors), also one the app
 *     loads later, whose failure is a rejected promise, or
 *   - nothing has rendered into #root after BOOT_TIMEOUT_MS.
 * In a browser, code that did not arrive (the network changed or went away) loads the page once more
 * by itself; if that does not help, the notice says so, with a button: "too old" sent people the
 * wrong way.
 * The notice removes itself if the app does start after all, or its style sheet arrives late.
 */
(function (w, d) {
  "use strict";
  var BOOT_TIMEOUT_MS = 12000;
  var shown = false;
  var box = null;

  function mounted() {
    var r = d.getElementById("root");
    return !!(r && r.firstChild);
  }

  function missingFeatures() {
    var m = [];
    if (typeof w.Promise !== "function") m.push("Promise");
    if (typeof w.fetch !== "function") m.push("fetch");
    if (typeof w.Map !== "function" || typeof w.Set !== "function") m.push("Map/Set");
    if (typeof Object.assign !== "function") m.push("Object.assign");
    if (typeof Object.entries !== "function") m.push("Object.entries");
    if (typeof Array.prototype.includes !== "function") m.push("Array.includes");
    if (w.CSS && typeof w.CSS.supports === "function" && !w.CSS.supports("display", "grid")) m.push("CSS grid");
    return m;
  }

  // The app's stylesheet sets margin:0 on <body>; a WebView that dropped the sheet leaves the
  // default 8px. The React tree still renders then, so mounted() alone cannot see it. The sheet's own
  // colours are asked for too: a current phone, its app back from the background, can answer this
  // check wrongly once, and the notice then covered a working app.
  function stylesMissing() {
    try {
      if (typeof w.getComputedStyle !== "function" || !d.body) return false;
      var m = w.getComputedStyle(d.body).marginTop;
      if (typeof m !== "string" || m === "" || m === "0px" || m === "0") return false;
      var s = w.getComputedStyle(d.documentElement);
      var c = s && typeof s.getPropertyValue === "function" ? s.getPropertyValue("--color-surface") : "";
      return !c;
    } catch (err) {
      return false;
    }
  }

  // The app itself has its files with it; only a page from a server can lose them on the way.
  function fromServer() {
    var l = w.location;
    return !!l && /^https?:$/.test(l.protocol || "") && (l.hostname || "") !== "tauri.localhost";
  }

  // Loads the page again, once within half a minute. False where that was done, or cannot be
  // remembered: never round and round.
  function loadedAgain() {
    var KEY = "ps4upload.boot-reload-at";
    try {
      var last = Number(w.sessionStorage.getItem(KEY) || 0);
      var now = new Date().getTime();
      if (now - last < 30000) return false;
      w.sessionStorage.setItem(KEY, String(now));
    } catch (err) {
      return false;
    }
    w.location.reload();
    return true;
  }

  function show(reason, force, lost) {
    if (shown || (!force && mounted())) return;
    shown = true;
    box = d.createElement("div");
    box.id = "ps4u-boot-notice";
    box.setAttribute("role", "alert");
    // Fixed: #root fills the window, so a box after it would sit below what can be seen.
    box.style.cssText =
      "position:fixed;z-index:2147483647;top:10vh;left:16px;right:16px;max-height:80vh;overflow:auto;font:16px/1.5 -apple-system,BlinkMacSystemFont,Segoe UI,Roboto,sans-serif;max-width:560px;margin:0 auto;padding:24px;color:#111;background:#fff;border:1px solid #ccc;border-radius:8px";
    var h = d.createElement("h1");
    h.style.cssText = "font-size:20px;margin:0 0 12px";
    h.appendChild(d.createTextNode(lost ? "PS4Upload could not be loaded" : "PS4Upload cannot start in this web view"));
    var p = d.createElement("p");
    p.appendChild(
      d.createTextNode(
        lost
          ? "Part of the page did not arrive. Check this device's connection and that PS4Upload is still running on the computer or server it comes from, then load the page again."
          : "The system component that draws this app is too old or blocked part of it. Update PS4Upload first. If it still does not start, update your operating system (on a Mac, macOS itself: a newer Safari does not change it), or the browser if this is a web page.",
      ),
    );
    var q = d.createElement("p");
    q.style.cssText = "font-size:13px;color:#555;word-break:break-word";
    var ua = (w.navigator && w.navigator.userAgent) || "unknown";
    q.appendChild(d.createTextNode("Reason: " + reason + " | " + ua + " | Include this when you report the problem."));
    box.appendChild(h);
    box.appendChild(p);
    if (lost) {
      var b = d.createElement("button");
      b.style.cssText = "font:inherit;padding:8px 16px;border:1px solid #888;border-radius:8px;background:#f3f3f3;color:#111;cursor:pointer";
      b.appendChild(d.createTextNode("Load again"));
      b.onclick = function () {
        w.location.reload();
      };
      box.appendChild(b);
    }
    box.appendChild(q);
    (d.body || d.documentElement).appendChild(box);
  }

  function hide() {
    if (box && box.parentNode) box.parentNode.removeChild(box);
    box = null;
    shown = false;
  }

  var missing = missingFeatures();
  if (missing.length) show("missing " + missing.join(", "));

  var BROKEN = /SyntaxError|Unexpected (token|identifier|number|end)|Invalid regular expression|BigInt|not a function|is not defined|Can't find variable/i;

  // show() does nothing once the app has rendered, so only a failed start is told here.
  w.addEventListener("unhandledrejection", function (e) {
    var r = e && e.reason;
    var msg = r ? (r.name ? r.name + ": " : "") + (r.message || String(r)) : "";
    if (BROKEN.test(msg)) show(msg);
  });

  w.addEventListener(
    "error",
    function (e) {
      var t = e && e.target;
      if (t && t !== w && t.tagName === "SCRIPT") {
        if (fromServer() && !mounted() && loadedAgain()) return;
        show("script failed to load", false, fromServer());
        return;
      }
      var msg = (e && e.message) || "";
      if (BROKEN.test(msg)) {
        show(msg);
      }
    },
    true,
  );

  var unstyled = 0;
  w.setTimeout(function check() {
    if (mounted()) {
      if (stylesMissing()) {
        // Three looks a second apart, then looked at again for as long as the notice is up.
        unstyled++;
        if (unstyled >= 3) show("the stylesheet was not applied", true);
        w.setTimeout(check, 1000);
      } else if (shown) {
        hide();
      }
      return;
    }
    show("the app did not start within " + BOOT_TIMEOUT_MS / 1000 + " seconds");
    w.setTimeout(check, 1000);
  }, BOOT_TIMEOUT_MS);
})(window, document);
