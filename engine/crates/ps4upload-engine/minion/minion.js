/* PS4Upload Minion: the little script of the PS4 browser pages. Plain ES5 for the PS4's old
 * browser (no arrow functions, block-scoped declarations, template strings or fetch): the
 * engine's tests refuse them.
 *
 * - The pointer the left stick moves focuses what it is over, so the highlighted control and
 *   the one ✕ presses are the same.
 * - The arrow buttons move the focus to the nearest control in that direction, except in the
 *   PS4's own browser: its ✕ presses what the pointer is over, never the focus (seen on a PS4
 *   Pro, 9.00), so there the left stick alone chooses, and nothing is focused for it at the start.
 * - In the PS4Upload Minion app's own window ○ arrives as Esc and goes nowhere by itself (seen on
 *   a PS4 Pro, 9.00): it goes back a page, and closes Minion on its first page. The helper's pages
 *   say they are in that window (data-app); the computer's are opened from them with "app=1".
 * - A page with data-poll asks that address every few seconds and updates its progress bars;
 *   when what is listed changes (data-sig), the page reloads.
 */
(function () {
  var doc = document;
  var ps4 = /PlayStation 4/.test(navigator.userAgent || "");

  function focusable(el) {
    if (!el || el.nodeType !== 1 || el.disabled) return false;
    var tag = el.tagName;
    if (tag === "A") return !!el.getAttribute("href");
    return tag === "BUTTON" || tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA";
  }

  function all() {
    var list = doc.querySelectorAll("a[href],button,input,select,textarea");
    var out = [];
    for (var i = 0; i < list.length; i++) {
      if (focusable(list[i]) && list[i].type !== "hidden" && list[i].offsetWidth > 0) out.push(list[i]);
    }
    return out;
  }

  function centre(r) {
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  }

  /* The nearest control from "from" in direction "dir": ahead of it, the distance along the way
   * counted once and the distance across it three times. */
  function nearest(from, dir) {
    var items = all();
    if (!from || !focusable(from)) return items.length ? items[0] : null;
    var a = centre(from.getBoundingClientRect());
    var best = null;
    var bestScore = 0;
    for (var i = 0; i < items.length; i++) {
      var el = items[i];
      if (el === from) continue;
      var b = centre(el.getBoundingClientRect());
      var dx = b.x - a.x;
      var dy = b.y - a.y;
      var along;
      var across;
      if (dir === "left") { along = -dx; across = dy; }
      else if (dir === "right") { along = dx; across = dy; }
      else if (dir === "up") { along = -dy; across = dx; }
      else { along = dy; across = dx; }
      if (along <= 1) continue;
      var score = along + Math.abs(across) * 3;
      if (best === null || score < bestScore) {
        best = el;
        bestScore = score;
      }
    }
    return best;
  }

  function show(el) {
    var r = el.getBoundingClientRect();
    var h = window.innerHeight || doc.documentElement.clientHeight;
    if (r.top < 80) window.scrollBy(0, r.top - 80);
    else if (r.bottom > h - 40) window.scrollBy(0, r.bottom - h + 40);
  }

  doc.addEventListener("mouseover", function (e) {
    var t = e.target;
    while (t && t !== doc.body) {
      if (focusable(t)) {
        if (doc.activeElement !== t) t.focus();
        return;
      }
      t = t.parentNode;
    }
  }, false);

  var app = doc.body.getAttribute("data-app");
  try {
    if (!app && /[?&]app=1(&|$)/.test(window.location.search)) window.sessionStorage.setItem("minion_app", "1");
    if (!app) app = window.sessionStorage.getItem("minion_app");
  } catch (err) { /* no storage: ○ does nothing there, the links still work */ }

  function back() {
    var forms = doc.forms;
    if (app === "home") {
      for (var i = 0; i < forms.length; i++) {
        if (forms[i].getAttribute("action") === "/close") {
          forms[i].submit();
          return;
        }
      }
    }
    window.history.back();
  }

  doc.addEventListener("keydown", function (e) {
    if (ps4 && app && e.keyCode === 27) back();
    if (ps4) return;
    var k = e.keyCode;
    var dir = k === 37 ? "left" : k === 38 ? "up" : k === 39 ? "right" : k === 40 ? "down" : null;
    if (!dir) return;
    var cur = doc.activeElement;
    if (cur && cur.tagName === "SELECT") return;
    if (cur && cur.tagName === "INPUT" && (dir === "left" || dir === "right") && cur.type !== "radio") return;
    var next = nearest(cur, dir);
    if (next) {
      next.focus();
      show(next);
      if (e.preventDefault) e.preventDefault();
    }
  }, false);

  function first() {
    var main = doc.getElementById("main");
    var list = main ? main.querySelectorAll("a[href],button,input,select") : [];
    var h = window.innerHeight || doc.documentElement.clientHeight;
    for (var i = 0; i < list.length; i++) {
      if (focusable(list[i]) && list[i].type !== "hidden") {
        /* Only when it is on screen: the page opens at its top, not scrolled to it. */
        if (list[i].getBoundingClientRect().bottom <= h) list[i].focus();
        return;
      }
    }
  }

  function poll(url, every) {
    var busy = false;
    setInterval(function () {
      if (busy) return;
      busy = true;
      var x = new XMLHttpRequest();
      x.open("GET", url, true);
      x.onreadystatechange = function () {
        if (x.readyState !== 4) return;
        busy = false;
        if (x.status !== 200) return;
        var data;
        try { data = JSON.parse(x.responseText); } catch (err) { return; }
        if (data.sig !== doc.body.getAttribute("data-sig")) {
          window.location.reload();
          return;
        }
        var items = data.items || [];
        for (var i = 0; i < items.length; i++) {
          var it = items[i];
          var text = doc.getElementById("s-" + it.id);
          if (text) text.innerHTML = "";
          if (text) text.appendChild(doc.createTextNode(it.text));
          var fill = doc.getElementById("p-" + it.id);
          if (fill) fill.style.width = it.percent + "%";
        }
      };
      x.send(null);
    }, every);
  }

  /* A game or package without an icon: an empty square instead of a broken picture. */
  doc.addEventListener("error", function (e) {
    var t = e.target;
    if (t && t.tagName === "IMG") t.style.visibility = "hidden";
  }, true);
  for (var k = 0; k < doc.images.length; k++) {
    if (doc.images[k].complete && !doc.images[k].naturalWidth) doc.images[k].style.visibility = "hidden";
  }

  var url = doc.body.getAttribute("data-poll");
  if (url) poll(url, 2500);
  if (!ps4) first();
})();
