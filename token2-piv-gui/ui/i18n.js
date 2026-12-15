/* Token2 Key Manager — lightweight i18n runtime (Phase 1).
 *
 * Approach: the English UI text is the key. Translation catalogs
 * (locales/<lang>.json) map the exact English source string to its
 * translation. A DOM pass plus a MutationObserver translate text nodes
 * and the placeholder / title / aria-label attributes as the app renders.
 *
 * Safety: only text that EXACTLY matches a catalog entry is replaced, so
 * device data (serials, AAGUIDs, OTP codes, account names) is never
 * touched — it is never a catalog key. Elements carrying such data also
 * use the `.mono` class or `data-no-i18n`, which the pass skips outright.
 *
 * Nothing here contacts the network; catalogs are bundled app assets.
 */
(function () {
  "use strict";

  var SUPPORTED = ["en", "fr-CH", "de-CH"];
  var STORE_KEY = "t2-lang";
  var catalogs = { en: {} };          // lang -> { englishSource: translation }
  var lang = "en";
  var ready = false;

  // Remember the original English for every node/attr we touch, so a later
  // language switch re-translates from English rather than from a previous
  // translation.
  var origText = new WeakMap();        // textNode -> original string
  var origAttr = new WeakMap();        // element  -> { attr: original }

  var TR_ATTRS = ["placeholder", "title", "aria-label"];

  function detectLang() {
    try {
      var saved = localStorage.getItem(STORE_KEY);
      if (saved && SUPPORTED.indexOf(saved) !== -1) return saved;
    } catch (e) {}
    var nav = (navigator.language || "en").toLowerCase();
    if (nav.indexOf("fr") === 0) return "fr-CH";
    if (nav.indexOf("de") === 0) return "de-CH";
    return "en";
  }

  function lookup(src) {
    var key = src.trim();
    if (!key) return null;
    var table = catalogs[lang];
    if (!table) return null;
    var hit = table[key];
    if (hit == null) return null;
    // Preserve the original leading / trailing whitespace of the node.
    var lead = src.match(/^\s*/)[0];
    var trail = src.match(/\s*$/)[0];
    return lead + hit + trail;
  }

  function skip(el) {
    if (!el) return false;
    if (el.closest && el.closest("[data-no-i18n]")) return true;
    if (el.classList && el.classList.contains("mono")) return true;
    var tag = el.nodeName;
    return tag === "SCRIPT" || tag === "STYLE" || tag === "SVG" ||
           tag === "svg" || tag === "PATH" || tag === "CODE";
  }

  function translateTextNode(node) {
    var parent = node.parentNode;
    if (!parent || skip(parent)) return;
    var original = origText.has(node) ? origText.get(node) : node.nodeValue;
    var out = lookup(original);
    if (out != null) {
      if (!origText.has(node)) origText.set(node, original);
      if (node.nodeValue !== out) node.nodeValue = out;
    } else if (origText.has(node)) {
      // Back to English (or a lang without this entry).
      node.nodeValue = origText.get(node);
    }
  }

  function translateAttrs(el) {
    if (skip(el)) return;
    for (var i = 0; i < TR_ATTRS.length; i++) {
      var a = TR_ATTRS[i];
      if (!el.hasAttribute(a)) continue;
      var store = origAttr.get(el) || {};
      var original = (a in store) ? store[a] : el.getAttribute(a);
      var out = lookup(original);
      var target;
      if (out != null) {
        if (!(a in store)) { store[a] = original; origAttr.set(el, store); }
        target = out.trim();
      } else if (a in store) {
        target = store[a];
      } else {
        continue;
      }
      // Only write when it actually changes — writing the same value still
      // fires an attributes mutation and would loop the observer forever.
      if (el.getAttribute(a) !== target) el.setAttribute(a, target);
    }
  }

  function walk(root) {
    if (!root) return;
    if (root.nodeType === 3) { translateTextNode(root); return; }
    if (root.nodeType !== 1) return;
    if (skip(root)) return;
    translateAttrs(root);
    var tw = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, null, false);
    var batch = [], n;
    while ((n = tw.nextNode())) batch.push(n);
    for (var i = 0; i < batch.length; i++) translateTextNode(batch[i]);
    // Attributes on descendants.
    var els = root.querySelectorAll ? root.querySelectorAll("[placeholder],[title],[aria-label]") : [];
    for (var j = 0; j < els.length; j++) translateAttrs(els[j]);
  }

  // The app re-renders text on several intervals (status ~800ms, poller ~1s,
  // OATH tick ~1s). To stay cheap and avoid feeding our own writes back into
  // the observer, we (a) coalesce mutations into ONE pass per animation frame
  // and (b) disconnect the observer while we write, then reconnect.
  var observing = false;
  var scheduled = false;
  var pendingNodes = [];   // added nodes to walk
  var pendingText = [];    // changed text nodes
  var pendingAttrs = [];   // elements whose watched attrs changed

  var observer = new MutationObserver(function (muts) {
    if (!ready) return;
    for (var i = 0; i < muts.length; i++) {
      var m = muts[i];
      if (m.type === "characterData") { pendingText.push(m.target); }
      else if (m.type === "attributes") { if (m.target) pendingAttrs.push(m.target); }
      else { for (var j = 0; j < m.addedNodes.length; j++) pendingNodes.push(m.addedNodes[j]); }
    }
    schedule();
  });

  var raf = window.requestAnimationFrame
    ? function (f) { window.requestAnimationFrame(f); }
    : function (f) { setTimeout(f, 16); };

  function schedule() {
    if (scheduled) return;
    scheduled = true;
    raf(flush);
  }

  function flush() {
    scheduled = false;
    if (!ready) return;
    var nodes = pendingNodes, texts = pendingText, attrs = pendingAttrs;
    pendingNodes = []; pendingText = []; pendingAttrs = [];
    stopObserver();                       // our writes must not re-enter
    try {
      for (var i = 0; i < nodes.length; i++) { if (nodes[i] && nodes[i].isConnected !== false) walk(nodes[i]); }
      for (var j = 0; j < texts.length; j++) { if (texts[j] && texts[j].isConnected !== false) translateTextNode(texts[j]); }
      for (var k = 0; k < attrs.length; k++) { if (attrs[k] && attrs[k].isConnected !== false) translateAttrs(attrs[k]); }
    } finally {
      startObserver();
    }
  }

  function translateAll() {
    if (!document.body) return;
    stopObserver();
    try { walk(document.body); } finally { startObserver(); }
  }

  function startObserver() {
    if (observing || !document.body) return;
    observer.observe(document.body, {
      subtree: true, childList: true, characterData: true,
      attributes: true, attributeFilter: TR_ATTRS
    });
    observing = true;
  }

  function stopObserver() {
    observer.disconnect();
    observing = false;
  }

  function applyLang(next, persist) {
    if (SUPPORTED.indexOf(next) === -1) next = "en";
    lang = next;
    document.documentElement.setAttribute("lang", next.split("-")[0]);
    if (persist) { try { localStorage.setItem(STORE_KEY, next); } catch (e) {} }
    markActive();
    // Ensure the target catalog is loaded before (re)translating.
    loadCatalog(next).then(function () { if (ready) translateAll(); });
  }

  function loadCatalog(code) {
    if (code === "en") return Promise.resolve();
    if (catalogs[code]) return Promise.resolve();   // already loaded
    return fetch("locales/" + code + ".json")
      .then(function (r) { return r.ok ? r.json() : {}; })
      .then(function (data) { catalogs[code] = data || {}; })
      .catch(function () { catalogs[code] = {}; });
  }

  // Public API (used by app.js for programmatic strings / toasts).
  var I18n = {
    get lang() { return lang; },
    supported: SUPPORTED.slice(),
    // Translate a programmatic string; unknown strings pass through (English).
    t: function (src, params) {
      if (src == null) return src;
      var s = String(src);
      var table = catalogs[lang] || {};
      var out = (table[s] != null) ? table[s] : s;
      if (params) out = out.replace(/\{(\w+)\}/g, function (_, k) {
        return (params[k] != null) ? params[k] : "{" + k + "}";
      });
      return out;
    },
    set: function (code) { applyLang(code, true); },
    retranslate: translateAll
  };
  window.I18n = I18n;

  function markActive() {
    var opts = document.querySelectorAll("[data-lang]");
    for (var i = 0; i < opts.length; i++) {
      var on = opts[i].getAttribute("data-lang") === lang;
      opts[i].classList.toggle("active", on);
      opts[i].setAttribute("aria-pressed", on ? "true" : "false");
    }
    var sel = document.getElementById("lang-select");
    if (sel && sel.value !== lang) sel.value = lang;
  }

  function buildSwitcher() {
    // Primary: a tiny <select> in the menubar, next to the theme button
    // (defined in index.html). A header select works fine — unlike one inside
    // a menu dropdown, nothing closes it on an outside click.
    var sel = document.getElementById("lang-select");
    if (!sel) {
      var host = document.getElementById("menubar");
      if (host) {
        sel = document.createElement("select");
        sel.id = "lang-select";
        sel.className = "lang-select";
        sel.setAttribute("data-no-i18n", "");
        var names = { "en": "EN", "fr-CH": "FR", "de-CH": "DE" };
        SUPPORTED.forEach(function (c) {
          var o = document.createElement("option");
          o.value = c; o.textContent = names[c] || c;
          sel.appendChild(o);
        });
        var themeBtn = document.getElementById("btn-theme");
        if (themeBtn && themeBtn.parentNode) themeBtn.parentNode.insertBefore(sel, themeBtn);
        else host.appendChild(sel);
      }
    }
    if (sel && !sel._i18nBound) {
      sel.addEventListener("change", function () { applyLang(sel.value, true); });
      sel._i18nBound = true;
    }
    // Optional: also bind any [data-lang] buttons, if a build uses them.
    var opts = document.querySelectorAll("[data-lang]");
    for (var i = 0; i < opts.length; i++) {
      (function (btn) {
        if (btn._i18nBound) return;
        btn.addEventListener("click", function () { applyLang(btn.getAttribute("data-lang"), true); });
        btn._i18nBound = true;
      })(opts[i]);
    }
    markActive();
  }

  // Localize the browser's native minlength validation bubble ("Please lengthen
  // this text to N characters…"), which the browser emits in its own locale.
  // On 'invalid' for a too-short field we substitute a translated message; it is
  // cleared on the next input so other validators (e.g. "Does not match", set by
  // the app on 'input' — registered after this one, so it wins) still work.
  function setupValidation() {
    document.addEventListener("invalid", function (e) {
      if (!ready) return;
      var el = e.target;
      if (el && el.validity && el.validity.tooShort) {
        el._i18nMsg = true;
        try {
          el.setCustomValidity(I18n.t("Please use at least {min} characters ({n} so far).",
            { min: el.minLength, n: (el.value || "").length }));
        } catch (_) {}
      }
    }, true);
    document.addEventListener("input", function (e) {
      var el = e.target;
      if (el && el._i18nMsg) {
        el._i18nMsg = false;
        try { el.setCustomValidity(""); } catch (_) {}
      }
    }, true);
  }

  function init() {
    lang = detectLang();
    document.documentElement.setAttribute("lang", lang.split("-")[0]);
    startObserver();
    buildSwitcher();
    setupValidation();
    loadCatalog(lang).then(function () {
      ready = true;
      translateAll();
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
