/*
 * littera landing page effects.
 * Vanilla JavaScript only: no dependencies, no network requests, no build step.
 * Works when served from GitHub Pages, from the /littera/ subpath, and from file://.
 *
 * The DOM contract is provided by docs/index.html:
 *   canvas#fx-bg, h1[data-scramble], pre#demo-screen, [data-reveal],
 *   img[data-tilt], .copy-btn[data-copy], [data-count] with optional data-decimals.
 *
 * Every effect runs inside its own try/catch so one failure never stops the rest.
 * Missing elements are skipped silently and prefers-reduced-motion is honored.
 */
(function () {
  'use strict';

  if (document.documentElement) {
    document.documentElement.classList.add('js');
  }

  var reduceQuery = window.matchMedia ? window.matchMedia('(prefers-reduced-motion: reduce)') : null;

  function prefersReducedMotion() {
    return !!(reduceQuery && reduceQuery.matches);
  }

  // Run a function that may keep running later (animation loops, observers).
  // Errors are swallowed on purpose: the page must degrade gracefully.
  function isolate(fn) {
    try {
      fn();
    } catch (error) {
      // Deliberately ignored. No console output in production.
    }
  }

  function requestFrame(callback) {
    if (typeof window.requestAnimationFrame === 'function') {
      return window.requestAnimationFrame(callback);
    }
    return setTimeout(function () {
      callback(Date.now());
    }, 16);
  }

  function cancelFrame(id) {
    if (typeof window.cancelAnimationFrame === 'function') {
      window.cancelAnimationFrame(id);
    } else {
      clearTimeout(id);
    }
  }

  // Subscribe to prefers-reduced-motion changes across old and new browsers.
  function onReduceMotionChange(handler) {
    if (!reduceQuery) return;
    if (typeof reduceQuery.addEventListener === 'function') {
      reduceQuery.addEventListener('change', handler);
    } else if (typeof reduceQuery.addListener === 'function') {
      reduceQuery.addListener(handler);
    }
  }

  function hasObserver() {
    return typeof window.IntersectionObserver === 'function';
  }

  /* ------------------------------------------------------------------ *
   * 1. Glyph rain on canvas#fx-bg
   * ------------------------------------------------------------------ */
  function initGlyphRain() {
    var canvas = document.querySelector('canvas#fx-bg');
    if (!canvas || typeof canvas.getContext !== 'function') return;
    var ctx = canvas.getContext('2d');
    if (!ctx) return;

    // Symbol set plus letters. Box drawing characters keep the terminal feel.
    var GLYPHS = '{}[]<>/\\=+*#01$~' + '\u2500\u2502\u250c\u2510' +
      'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ';
    // Low contrast mint, blue and grey. Alpha is applied per glyph below.
    var COLORS = ['125,235,200', '125,180,250', '160,170,184'];

    var width = 0;
    var height = 0;
    var dpr = 1;
    var fontSize = 13;
    var colWidth = 16;
    var lineHeight = 18;
    var rowCount = 10;
    var columns = [];
    var rafId = 0;
    var lastTime = 0;
    var running = false;
    var resizeQueued = false;

    function randomGlyph() {
      return GLYPHS.charAt(Math.floor(Math.random() * GLYPHS.length));
    }

    function randomRange(min, max) {
      return min + Math.random() * (max - min);
    }

    function fillGlyphs(count) {
      var out = [];
      for (var i = 0; i < count; i++) out.push(randomGlyph());
      return out;
    }

    function createColumn(rows) {
      var trail = Math.max(5, Math.round(randomRange(6, 15)));
      var y = randomRange(-rows, rows);
      return {
        y: y,
        lastHead: Math.floor(y),
        speed: randomRange(3, 8), // rows per second, slow drift
        trail: trail,
        glyphs: fillGlyphs(trail),
        drift: randomRange(0.4, 1.6), // horizontal sway in CSS pixels
        phase: randomRange(0, Math.PI * 2),
        color: COLORS[0],
        alpha: randomRange(0.75, 1)
      };
    }

    function resize() {
      var w = canvas.clientWidth || window.innerWidth || document.documentElement.clientWidth || 0;
      var h = canvas.clientHeight || window.innerHeight || document.documentElement.clientHeight || 0;
      if (!w || !h) return;

      width = w;
      height = h;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      if (!(dpr > 0)) dpr = 1;

      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

      // About 45 to 70 columns depending on the viewport width.
      var count = Math.max(45, Math.min(70, Math.round(width / 22)));
      colWidth = width / count;
      fontSize = Math.max(9, Math.min(16, colWidth * 0.92));
      lineHeight = fontSize * 1.22;
      rowCount = Math.max(1, Math.ceil(height / lineHeight));

      // Keep existing columns alive across resizes; add or drop the extras.
      var next = [];
      for (var i = 0; i < count; i++) {
        var col = columns[i] || createColumn(rowCount);
        col.color = COLORS[i % COLORS.length];
        if (col.lastHead - col.trail > rowCount) {
          col.y = -randomRange(1, 10);
          col.lastHead = Math.floor(col.y);
        }
        next.push(col);
      }
      columns = next;
    }

    function draw(dt, now) {
      ctx.clearRect(0, 0, width, height);
      ctx.font = fontSize.toFixed(1) + 'px ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
      ctx.textAlign = 'left';
      ctx.textBaseline = 'top';

      for (var c = 0; c < columns.length; c++) {
        var col = columns[c];
        col.y += col.speed * dt;
        var head = Math.floor(col.y);

        // Recycle the column above the viewport once its tail has left.
        if (head - col.trail > rowCount) {
          col.y = -randomRange(1, 10);
          col.speed = randomRange(3, 8);
          col.trail = Math.max(5, Math.round(randomRange(6, 15)));
          col.glyphs = fillGlyphs(col.trail);
          col.drift = randomRange(0.4, 1.6);
          col.alpha = randomRange(0.75, 1);
          head = Math.floor(col.y);
          col.lastHead = head;
        } else {
          // One new glyph enters at the head for every row the column moves.
          while (head > col.lastHead) {
            col.glyphs.unshift(randomGlyph());
            col.glyphs.pop();
            col.lastHead++;
          }
          if (head < col.lastHead) col.lastHead = head;
        }

        var sway = Math.sin(now * 0.0004 + col.phase) * col.drift;
        var x = c * colWidth + (colWidth - fontSize * 0.6) / 2 + sway;
        ctx.fillStyle = 'rgb(' + col.color + ')';

        for (var k = 0; k < col.trail; k++) {
          var row = head - k;
          if (row < 0 || row >= rowCount) continue;
          var remaining = 1 - k / col.trail;
          var alpha = (0.05 + 0.22 * remaining * remaining) * col.alpha;
          ctx.globalAlpha = alpha;
          ctx.fillText(col.glyphs[k] || randomGlyph(), x, row * lineHeight);
        }
      }
      ctx.globalAlpha = 1;
    }

    function frame(now) {
      if (!running) return;
      rafId = requestFrame(frame);
      if (!lastTime) lastTime = now;
      var dt = (now - lastTime) / 1000;
      lastTime = now;
      if (dt < 0) dt = 0;
      if (dt > 0.1) dt = 0.1; // Do not jump after the tab was paused.
      if (width && height) draw(dt, now);
    }

    function clearCanvas() {
      if (!width || !height) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);
    }

    function start() {
      if (running || document.hidden || prefersReducedMotion()) return;
      if (!width || !height) resize();
      if (!width || !height) return;
      running = true;
      lastTime = 0;
      rafId = requestFrame(frame);
    }

    function stop(clear) {
      running = false;
      if (rafId) {
        cancelFrame(rafId);
        rafId = 0;
      }
      if (clear) clearCanvas();
    }

    function handleResize() {
      if (resizeQueued) return;
      resizeQueued = true;
      requestFrame(function () {
        resizeQueued = false;
        resize();
        if (!running) clearCanvas();
      });
    }

    resize();

    if (prefersReducedMotion()) {
      // Leave the canvas empty when motion is reduced.
      clearCanvas();
    } else {
      start();
    }

    window.addEventListener('resize', handleResize, false);
    window.addEventListener('orientationchange', handleResize, false);

    document.addEventListener('visibilitychange', function () {
      if (document.hidden) stop(false);
      else start();
    });

    onReduceMotionChange(function () {
      if (prefersReducedMotion()) stop(true);
      else start();
    });
  }

  /* ------------------------------------------------------------------ *
   * 2. Text scramble on h1[data-scramble]
   * ------------------------------------------------------------------ */
  // Collect every text node under root so nested markup (spans, links) survives.
  function collectTextNodes(root, out) {
    var kids = root.childNodes || [];
    for (var i = 0; i < kids.length; i++) {
      var node = kids[i];
      if (node.nodeType === 3) {
        out.push(node);
      } else if (node.childNodes && node.childNodes.length) {
        collectTextNodes(node, out);
      }
    }
  }

  function scrambleHeading(el) {
    // Keep the real text in data-text so a later run never loses it.
    var stored = el.getAttribute('data-text');
    var raw = stored !== null ? stored : el.textContent;
    var original = String(raw === null || raw === undefined ? '' : raw).replace(/\s+/g, ' ').trim();
    if (!original) return;

    el.setAttribute('data-text', original);
    el.setAttribute('aria-label', original);

    // With reduced motion the authored heading stays exactly as it is.
    if (prefersReducedMotion()) return;

    // Scramble text nodes in place; child elements and their styles stay intact.
    var nodes = [];
    collectTextNodes(el, nodes);
    var segments = [];
    var total = 0;
    for (var n = 0; n < nodes.length; n++) {
      var node = nodes[n];
      var text = node.nodeValue === null || node.nodeValue === undefined ? '' : String(node.nodeValue);
      if (!text.length) continue;
      segments.push({ node: node, text: text, start: total });
      total += text.length;
    }
    if (!total) return;

    var POOL = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz0123456789{}[]<>/\\=+*#';
    var SPACE = /\s/;
    var duration = 900;
    var start = -1;
    var lastBurst = -Infinity;
    var burst = [];

    function randomChar() {
      return POOL.charAt(Math.floor(Math.random() * POOL.length));
    }

    function restore() {
      for (var s = 0; s < segments.length; s++) segments[s].node.nodeValue = segments[s].text;
    }

    function frame(now) {
      if (prefersReducedMotion()) {
        restore();
        return;
      }
      if (start < 0) start = now;

      var t = (now - start) / duration;
      if (t > 1) t = 1;

      // Refresh the garbage glyphs a few times per second instead of every frame.
      if (now - lastBurst > 45) {
        lastBurst = now;
        burst = [];
        for (var b = 0; b < total; b++) burst.push(randomChar());
      }

      var eased = 1 - (1 - t) * (1 - t); // ease out, left to right
      for (var s = 0; s < segments.length; s++) {
        var seg = segments[s];
        var out = '';
        for (var c = 0; c < seg.text.length; c++) {
          var ch = seg.text.charAt(c);
          var index = seg.start + c;
          if (SPACE.test(ch)) {
            out += ch;
            continue;
          }
          var threshold = total > 1 ? index / (total - 1) : 0;
          out += eased >= threshold ? ch : burst[index];
        }
        seg.node.nodeValue = out;
      }

      if (t < 1) {
        requestFrame(frame);
      } else {
        restore();
      }
    }

    requestFrame(frame);
  }

  function initScramble() {
    var headings = document.querySelectorAll('h1[data-scramble]');
    for (var i = 0; i < headings.length; i++) scrambleHeading(headings[i]);
  }

  /* ------------------------------------------------------------------ *
   * 3. Animated session inside pre#demo-screen
   * ------------------------------------------------------------------ */
  function initDemoScreen() {
    var pre = document.querySelector('#demo-screen');
    if (!pre) return;

    // Session script. Each line has a class and one or more styled segments.
    // Classes map to style.css: prompt, ok, dim, accent, err, caret.
    var SCRIPT = [
      {
        cls: 'prompt',
        segs: [
          { cls: 'prompt', text: '~ $ ' },
          { cls: 'accent', text: 'littera' }
        ]
      },
      {
        cls: 'dim',
        segs: [
          { cls: 'accent', text: '  littera 0.1.2' },
          { cls: 'dim', text: '   gpu: wgpu (Vulkan/DX12)   binary 4.05 MB' }
        ]
      },
      {
        cls: 'dim',
        segs: [
          { cls: 'dim', text: '  ' },
          { cls: 'accent', text: 'Ctrl+Shift+F' },
          { cls: 'dim', text: ' search   ' },
          { cls: 'accent', text: 'Ctrl+Shift+O' },
          { cls: 'dim', text: ' hints   ' },
          { cls: 'accent', text: 'Ctrl+Shift+Space' },
          { cls: 'dim', text: ' vi mode' }
        ]
      },
      {
        cls: 'prompt',
        segs: [
          { cls: 'prompt', text: '~ $ ' },
          { text: 'cargo test --workspace --quiet' }
        ]
      },
      {
        cls: 'ok',
        segs: [
          { cls: 'ok', text: 'test result: ok. 483 passed; 0 failed; 0 ignored' }
        ]
      },
      {
        cls: 'prompt',
        segs: [
          { cls: 'prompt', text: '~ $ ' },
          { text: 'littera --unknown-flag' }
        ]
      },
      {
        cls: 'err',
        segs: [
          { cls: 'err', text: 'littera: unknown option --unknown-flag' }
        ]
      },
      {
        cls: 'prompt',
        segs: [
          { cls: 'prompt', text: '~ $ ' },
          { cls: 'caret', text: '\u00a0' }
        ]
      }
    ];

    var CHAR_MS = 14;
    var LINE_PAUSE_MIN = 140;
    var LINE_PAUSE_MAX = 300;
    var RESTART_MS = 5000;

    // Build a line as one span with its class, holding one span per segment.
    // Display is set through inline styles so line breaks and segment layout
    // hold even if the stylesheet treats every span inside the pre as a block.
    function makeLine(spec) {
      var lineEl = document.createElement('span');
      lineEl.className = 'line' + (spec.cls ? ' ' + spec.cls : '');
      lineEl.style.display = 'block';
      var segEls = [];
      for (var i = 0; i < spec.segs.length; i++) {
        var seg = spec.segs[i];
        var segEl = document.createElement('span');
        if (seg.cls) segEl.className = seg.cls;
        segEl.style.display = seg.cls === 'caret' ? 'inline-block' : 'inline';
        lineEl.appendChild(segEl);
        segEls.push(segEl);
      }
      return { el: lineEl, segEls: segEls, spec: spec };
    }

    function scrollToEnd() {
      if (pre.scrollHeight > pre.clientHeight + 1) {
        pre.scrollTop = pre.scrollHeight;
      }
    }

    // Full result at once, used with prefers-reduced-motion.
    function renderStatic() {
      pre.textContent = '';
      for (var i = 0; i < SCRIPT.length; i++) {
        var built = makeLine(SCRIPT[i]);
        for (var s = 0; s < built.spec.segs.length; s++) {
          built.segEls[s].textContent = built.spec.segs[s].text;
        }
        pre.appendChild(built.el);
      }
      scrollToEnd();
    }

    // Type every line character by character, then restart after a pause.
    function play() {
      pre.textContent = '';
      var lineIndex = 0;

      function startLine() {
        if (lineIndex >= SCRIPT.length) {
          setTimeout(play, RESTART_MS);
          return;
        }

        var built = makeLine(SCRIPT[lineIndex]);
        pre.appendChild(built.el);
        scrollToEnd();

        // Flatten all segments of this line into one character queue.
        var queue = [];
        for (var s = 0; s < built.spec.segs.length; s++) {
          var text = built.spec.segs[s].text;
          for (var k = 0; k < text.length; k++) {
            queue.push({ seg: s, ch: text.charAt(k) });
          }
        }

        var pos = 0;
        function typeNext() {
          if (pos >= queue.length) {
            var hasNext = lineIndex + 1 < SCRIPT.length;
            lineIndex++;
            if (hasNext) {
              // The next line is its own block, so no newline node is needed.
              var pause = LINE_PAUSE_MIN + Math.random() * (LINE_PAUSE_MAX - LINE_PAUSE_MIN);
              setTimeout(startLine, pause);
            } else {
              setTimeout(play, RESTART_MS);
            }
            return;
          }

          var item = queue[pos++];
          built.segEls[item.seg].textContent += item.ch;
          if (pos % 3 === 0) scrollToEnd();
          setTimeout(typeNext, CHAR_MS);
        }

        setTimeout(typeNext, CHAR_MS);
      }

      startLine();
    }

    if (prefersReducedMotion()) {
      renderStatic();
    } else {
      play();
    }
  }

  /* ------------------------------------------------------------------ *
   * 4. Copy buttons: .copy-btn[data-copy]
   * ------------------------------------------------------------------ */
  function legacyCopy(text) {
    var area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.top = '0';
    area.style.left = '-9999px';
    area.style.opacity = '0';

    var active = document.activeElement;
    var ok = false;
    document.body.appendChild(area);
    try {
      area.focus();
      area.select();
      if (typeof area.setSelectionRange === 'function') {
        area.setSelectionRange(0, text.length);
      }
      ok = document.execCommand('copy') === true;
    } catch (error) {
      ok = false;
    }
    if (area.parentNode) area.parentNode.removeChild(area);

    if (active && active !== document.body && typeof active.focus === 'function') {
      try {
        active.focus();
      } catch (error) {
        // Focus restoration is best effort only.
      }
    }
    return ok;
  }

  function copyToClipboard(text, done) {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      var result = null;
      try {
        result = navigator.clipboard.writeText(text);
      } catch (error) {
        result = null;
      }
      if (result && typeof result.then === 'function') {
        var finished = false;
        var finish = function (ok) {
          if (finished) return;
          finished = true;
          done(ok);
        };
        result.then(function () {
          finish(true);
        }, function () {
          // Clipboard API unavailable or denied: try the legacy path.
          finish(legacyCopy(text));
        });
        return;
      }
    }
    done(legacyCopy(text));
  }

  function setupCopyButton(btn) {
    var text = btn.getAttribute('data-copy');
    if (text === null) return;

    var originalHtml = btn.innerHTML;
    var feedbackTimer = 0;
    var safetyTimer = 0;
    var busy = false;

    function settle(ok) {
      busy = false;
      if (safetyTimer) {
        clearTimeout(safetyTimer);
        safetyTimer = 0;
      }
      if (feedbackTimer) clearTimeout(feedbackTimer);

      if (ok) btn.classList.add('is-copied');
      else btn.classList.remove('is-copied');
      btn.textContent = ok ? 'Copied' : 'Copy failed';

      feedbackTimer = setTimeout(function () {
        feedbackTimer = 0;
        btn.classList.remove('is-copied');
        btn.innerHTML = originalHtml;
      }, 1200);
    }

    btn.addEventListener('click', function (event) {
      if (event && typeof event.preventDefault === 'function') event.preventDefault();
      if (busy) return;
      busy = true;

      // If the clipboard promise never settles, fall back instead of hanging.
      safetyTimer = setTimeout(function () {
        safetyTimer = 0;
        if (busy) settle(legacyCopy(text));
      }, 1000);

      copyToClipboard(text, settle);
    });
  }

  function initCopyButtons() {
    var buttons = document.querySelectorAll('.copy-btn');
    for (var i = 0; i < buttons.length; i++) setupCopyButton(buttons[i]);
  }

  /* ------------------------------------------------------------------ *
   * 5. Counters: [data-count] with optional data-decimals
   * ------------------------------------------------------------------ */
  function parseNumeric(text) {
    if (text === null || text === undefined) return NaN;
    var cleaned = String(text).replace(/,/g, '').trim();
    if (!cleaned) return NaN;
    var value = Number(cleaned);
    return isFinite(value) ? value : NaN;
  }

  function countDecimals(text) {
    var match = String(text === null || text === undefined ? '' : text).trim().match(/\.(\d+)/);
    return match ? Math.min(6, match[1].length) : 0;
  }

  function groupThousands(text) {
    var parts = text.split('.');
    parts[0] = parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, ',');
    return parts.join('.');
  }

  function formatCount(value, decimals) {
    var fixed = decimals > 0 ? value.toFixed(decimals) : String(Math.round(value));
    return groupThousands(fixed);
  }

  function initCounters() {
    var nodes = document.querySelectorAll('[data-count]');
    var items = [];

    for (var i = 0; i < nodes.length; i++) {
      var el = nodes[i];
      var attr = el.getAttribute('data-count');
      var target = parseNumeric(attr);
      var originalText = el.textContent || '';
      var numberMatch = originalText.match(/[-+]?\d[\d,]*(?:\.\d+)?/);
      var prefix = '';
      var suffix = '';
      var rawForDecimals = attr;

      // Keep any text around the number (for example a unit or a currency sign).
      if (numberMatch) {
        prefix = originalText.slice(0, numberMatch.index);
        suffix = originalText.slice(numberMatch.index + numberMatch[0].length);
        if (!(target === target)) {
          target = parseNumeric(numberMatch[0]);
          rawForDecimals = numberMatch[0];
        }
      }
      if (!(target === target)) continue; // NaN: leave the element untouched

      var decimalsAttr = el.getAttribute('data-decimals');
      var decimals;
      if (decimalsAttr !== null) {
        decimals = parseInt(decimalsAttr, 10);
        if (isNaN(decimals)) decimals = 0;
        decimals = Math.max(0, Math.min(6, decimals));
      } else {
        decimals = countDecimals(rawForDecimals);
      }

      var item = {
        el: el,
        target: target,
        decimals: decimals,
        prefix: prefix,
        suffix: suffix,
        done: false
      };
      items.push(item);

      // Start from zero until the counter scrolls into view.
      el.textContent = prefix + formatCount(0, decimals) + suffix;
    }

    function finish(item) {
      item.done = true;
      item.el.textContent = item.prefix + formatCount(item.target, item.decimals) + item.suffix;
    }

    function run(item) {
      if (item.done) return;
      if (prefersReducedMotion()) {
        finish(item);
        return;
      }

      var duration = 900;
      var start = -1;
      function step(now) {
        if (start < 0) start = now;
        var t = (now - start) / duration;
        if (t > 1) t = 1;
        var eased = 1 - Math.pow(1 - t, 3);
        item.el.textContent = item.prefix + formatCount(item.target * eased, item.decimals) + item.suffix;
        if (t < 1) requestFrame(step);
        else finish(item);
      }
      requestFrame(step);
    }

    if (prefersReducedMotion()) {
      for (var r = 0; r < items.length; r++) finish(items[r]);
      return;
    }

    if (!hasObserver()) {
      for (var n = 0; n < items.length; n++) run(items[n]);
      return;
    }

    for (var k = 0; k < items.length; k++) {
      (function (item) {
        var observer = new IntersectionObserver(function (entries) {
          for (var e = 0; e < entries.length; e++) {
            if (!entries[e].isIntersecting) continue;
            observer.disconnect();
            run(item);
            return;
          }
        }, { threshold: 0.35 });
        observer.observe(item.el);
      })(items[k]);
    }
  }

  /* ------------------------------------------------------------------ *
   * 6. Reveal on scroll: [data-reveal]
   * ------------------------------------------------------------------ */
  function initReveal() {
    var nodes = document.querySelectorAll('[data-reveal]');
    if (!nodes.length) return;

    if (prefersReducedMotion() || !hasObserver()) {
      for (var i = 0; i < nodes.length; i++) nodes[i].classList.add('is-visible');
      return;
    }

    var observer = new IntersectionObserver(function (entries) {
      var order = 0;
      for (var e = 0; e < entries.length; e++) {
        var entry = entries[e];
        if (!entry.isIntersecting) continue;
        var target = entry.target;
        if (!target.classList.contains('is-visible')) {
          // Stagger elements that enter the viewport in the same batch.
          target.style.transitionDelay = Math.min(order, 5) * 70 + 'ms';
          target.classList.add('is-visible');
          order++;
        }
        observer.unobserve(target);
      }
    }, { threshold: 0.15 });

    for (var j = 0; j < nodes.length; j++) observer.observe(nodes[j]);
  }

  /* ------------------------------------------------------------------ *
   * 7. Soft tilt on img[data-tilt]
   * ------------------------------------------------------------------ */
  function setupTilt(img) {
    var holder = null;
    if (typeof img.closest === 'function') holder = img.closest('figure');
    if (!holder) holder = img.parentElement;
    if (!holder || typeof holder.addEventListener !== 'function') return;

    function reset() {
      img.style.transform = '';
    }

    function apply(event) {
      if (prefersReducedMotion()) {
        reset();
        return;
      }
      var rect = holder.getBoundingClientRect();
      if (!rect.width || !rect.height) return;

      var px = (event.clientX - rect.left) / rect.width - 0.5;
      var py = (event.clientY - rect.top) / rect.height - 0.5;
      if (px < -0.5) px = -0.5;
      else if (px > 0.5) px = 0.5;
      if (py < -0.5) py = -0.5;
      else if (py > 0.5) py = 0.5;

      var rotateY = px * 8; // -4 to 4 degrees
      var rotateX = -py * 8; // -4 to 4 degrees
      img.style.transform = 'perspective(900px) rotateX(' + rotateX.toFixed(2) +
        'deg) rotateY(' + rotateY.toFixed(2) + 'deg)';
    }

    holder.addEventListener('pointermove', apply);
    holder.addEventListener('pointerleave', reset);
    holder.addEventListener('pointercancel', reset);
  }

  function initTilt() {
    if (prefersReducedMotion()) return;
    if (!window.matchMedia) return;
    var fine = window.matchMedia('(pointer: fine)');
    if (!fine || !fine.matches) return;

    var images = document.querySelectorAll('img[data-tilt]');
    for (var i = 0; i < images.length; i++) setupTilt(images[i]);
  }

  /* ------------------------------------------------------------------ *
   * Boot
   * ------------------------------------------------------------------ */
  function runAll() {
    isolate(initGlyphRain);
    isolate(initScramble);
    isolate(initDemoScreen);
    isolate(initCopyButtons);
    isolate(initCounters);
    isolate(initReveal);
    isolate(initTilt);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', runAll);
  } else {
    runAll();
  }
})();
