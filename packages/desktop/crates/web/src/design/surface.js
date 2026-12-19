// Runs before the document, in the page. Reports a pick, draws the agent's pointer, and nothing else: it takes no command
// the page could give. `token` ties each report to this page instance; `mode` is 'select' or 'preview'.
(token, mode) => {
  if (window.__zoesDesign) return;
  // wry defines `window.ipc` (frozen) after this script is added, so it is read when a message is sent.
  const post = (message) => window.ipc?.postMessage(JSON.stringify({ t: token, ...message }));
  const BLUE = '#2f80ed';
  const VIOLET = '#8952ec';
  const EASING = 'cubic-bezier(.77,0,.175,1)';
  const IDENT = /^[A-Za-z_][A-Za-z0-9_-]{0,63}$/;
  const cut = (text, max) => {
    const flat = String(text ?? '').replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').replace(/\s+/g, ' ').trim();
    return flat.length > max ? flat.slice(0, max - 1) + '…' : flat;
  };

  let host = null;
  let root = null;
  let box = null;
  let tip = null;
  let cursor = null;
  let outline = null;
  let bubble = null;
  let suspended = false;
  let hovered = null;
  let at = null;
  let fade = 0;

  const ensure = () => {
    if (root) {
      if (!host.isConnected) document.documentElement.append(host);
      return;
    }
    host = document.createElement('div');
    host.setAttribute('aria-hidden', 'true');
    host.inert = true;
    host.style.cssText = 'all:initial!important;position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;pointer-events:none!important;z-index:2147483647!important;overflow:hidden!important';
    root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
      *{pointer-events:none}
      .box{position:fixed;border:1.5px solid ${BLUE};background:rgba(47,128,237,.12);border-radius:3px;display:none}
      .tip{position:fixed;background:${BLUE};color:#fff;font:600 11px/16px -apple-system,system-ui,sans-serif;padding:2px 6px;border-radius:4px;white-space:nowrap;display:none}
      .outline{position:fixed;border:1.5px solid ${VIOLET};border-radius:3px;box-shadow:0 0 0 3px rgba(137,82,236,.18);opacity:0}
      .cursor{position:fixed;left:0;top:0;opacity:0}
      .cursor svg{position:absolute;left:-2px;top:-2px;width:22px;height:26px;filter:drop-shadow(0 1px 2px #24124666)}
      .bubble{position:absolute;left:20px;top:22px;white-space:nowrap;padding:5px 11px;border-radius:999px;font:500 12px/1.3 -apple-system,system-ui,sans-serif;color:#f2f2f3;background:rgba(36,36,40,.86);box-shadow:0 0 0 1px rgba(255,255,255,.12),0 2px 8px rgba(0,0,0,.25)}
    </style>
    <div class="box"></div><div class="tip"></div><div class="outline"></div>
    <div class="cursor"><svg viewBox="0 0 24 28"><path d="M2 2 L21 14 Q22 15 20 15.5 L13 16.5 L9 24 Q8 25 7.5 23 Z" fill="${VIOLET}" stroke="#fff" stroke-width="1.8" stroke-linejoin="round"/></svg><div class="bubble"></div></div>`;
    box = root.querySelector('.box');
    tip = root.querySelector('.tip');
    outline = root.querySelector('.outline');
    cursor = root.querySelector('.cursor');
    bubble = root.querySelector('.bubble');
    document.documentElement.append(host);
  };

  const tagOf = (el) => el.localName;

  const unique = (selector, el) => {
    try {
      const found = document.querySelectorAll(selector);
      return found.length === 1 && found[0] === el;
    } catch {
      return false;
    }
  };

  // The grammar is design/bridge.rs's `valid_selector`: segments joined by ' > ', each `#id` or `tag(.class)?(:nth-of-type(n))?`.
  const selectorFor = (el) => {
    if (el === document.documentElement) return 'html';
    const parts = [];
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      if (node.id && IDENT.test(node.id) && document.querySelectorAll('#' + node.id).length === 1) {
        parts.unshift('#' + node.id);
        break;
      }
      let part = tagOf(node);
      const first = [...node.classList].find((c) => IDENT.test(c));
      if (first) part += '.' + first;
      const same = node.parentElement ? [...node.parentElement.children].filter((c) => c.localName === node.localName) : [];
      if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(node) + 1) + ')';
      parts.unshift(part);
      if (parts.length > 24) return null;
      if (unique(parts.join(' > '), el)) return parts.join(' > ');
    }
    const selector = parts.join(' > ');
    return selector && unique(selector, el) ? selector : null;
  };

  const labelFor = (el) => cut(el.getAttribute('aria-label') || el.getAttribute('alt') || el.innerText || el.getAttribute('title') || '', 40) || '<' + tagOf(el) + '>';

  const place = (r, node) => {
    Object.assign(node.style, { left: r.left + 'px', top: r.top + 'px', width: r.width + 'px', height: r.height + 'px' });
  };

  const target = (e) => {
    let el = e.target instanceof Element ? e.target : null;
    while (el && !(el instanceof HTMLElement) && el !== document.documentElement) el = el.parentElement;
    return el instanceof HTMLElement ? el : null;
  };

  const hover = (el) => {
    hovered = el;
    ensure();
    if (!el) {
      box.style.display = tip.style.display = 'none';
      return;
    }
    const r = el.getBoundingClientRect();
    place(r, box);
    box.style.display = 'block';
    tip.textContent = tagOf(el) + '  ' + Math.round(r.width) + ' × ' + Math.round(r.height);
    tip.style.display = 'block';
    tip.style.left = Math.max(0, r.left) + 'px';
    tip.style.top = (r.top >= 22 ? r.top - 22 : r.bottom + 4) + 'px';
  };

  // The viewport is the device's whatever the system's scrollbar setting, so a page lays out at the width it is shown at.
  const chrome = () => {
    const style = document.createElement('style');
    style.textContent = '::-webkit-scrollbar{display:none}' + (mode === 'select' ? '*{cursor:crosshair!important}' : '');
    document.documentElement.append(style);
  };
  document.readyState === 'loading' ? addEventListener('DOMContentLoaded', chrome) : chrome();

  // WebRTC sends UDP to any address a page names (STUN, ICE), which neither the sandbox nor the content rules see. With no
  // constructor in reach there is no way to start one; frames and windows, which would give the page a fresh global,
  // are refused by the policy.
  for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCSessionDescription', 'RTCIceCandidate', 'WebTransport']) {
    try {
      Object.defineProperty(window, name, { value: undefined, writable: false, configurable: false });
    } catch {}
  }

  // The native file picker would hand the page a file of the user's; a click on a file input does nothing here.
  addEventListener('click', (e) => {
    if (e.target instanceof HTMLInputElement && e.target.type === 'file') e.preventDefault();
  }, true);

  if (mode === 'select') {
    let on = true;
    const swallow = (e) => {
      if (!on) return false;
      e.preventDefault();
      e.stopImmediatePropagation();
      return true;
    };
    for (const type of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'dblclick', 'auxclick', 'contextmenu', 'submit']) {
      addEventListener(type, swallow, true);
    }
    addEventListener('click', (e) => {
      if (!swallow(e)) return;
      const el = target(e);
      if (!el) return;
      const selector = selectorFor(el);
      const r = el.getBoundingClientRect();
      if (!selector || !(r.width > 0 && r.height > 0)) return;
      post({ kind: 'pick', selector, n: document.querySelectorAll(selector).length, label: labelFor(el), tag: tagOf(el), text: cut(el.innerText || '', 40), px: parseFloat(getComputedStyle(el).fontSize) || 0, x: r.left, y: r.top, w: r.width, h: r.height });
    }, true);
    addEventListener('mousemove', (e) => {
      const el = on ? target(e) : null;
      if (el && el !== hovered) hover(el);
    }, true);
    addEventListener('keydown', (e) => {
      if (on && e.key === 'Escape' && swallow(e)) {
        on = false;
        hover(null);
        document.documentElement.style.removeProperty('cursor');
        post({ kind: 'ended' });
      }
    }, true);
    const redraw = () => hovered && hover(hovered);
    addEventListener('scroll', redraw, { capture: true, passive: true });
    addEventListener('resize', redraw);
  }

  const pointer = (spec) => {
    const x = Number(spec.x), y = Number(spec.y), w = Number(spec.w), h = Number(spec.h);
    if (![x, y, w, h].every(Number.isFinite) || w <= 0 || h <= 0) return;
    ensure();
    clearTimeout(fade);
    const still = spec.reduced === true || matchMedia('(prefers-reduced-motion: reduce)').matches;
    const px = Math.min(Math.max(x + w / 2, 0), innerWidth - 2);
    const py = Math.min(Math.max(y + h / 2, 0), innerHeight - 2);
    const move = (value) => (cursor.style.transform = 'translate3d(' + value[0] + 'px,' + value[1] + 'px,0)');
    bubble.textContent = cut(spec.name, 40) || 'Agent';
    cursor.style.opacity = '1';
    // Retarget from where the pointer is drawn now, so an interrupted move doesn't jump.
    const from = at ? (() => { const m = new DOMMatrix(getComputedStyle(cursor).transform); return [m.m41, m.m42]; })() : [px, py];
    cursor.style.transition = 'none';
    move(from);
    cursor.getBoundingClientRect();
    cursor.style.transition = still ? 'none' : 'transform 300ms ' + EASING;
    move([px, py]);
    at = [px, py];
    place({ left: x, top: y, width: w, height: h }, outline);
    outline.style.transition = still ? 'none' : 'opacity 150ms ease-out';
    outline.style.opacity = '1';
    const room = bubble.offsetWidth + 24;
    bubble.style.left = px + room > innerWidth ? 'auto' : '20px';
    bubble.style.right = px + room > innerWidth ? '12px' : 'auto';
    bubble.style.top = py + 52 > innerHeight ? 'auto' : '22px';
    bubble.style.bottom = py + 52 > innerHeight ? '12px' : 'auto';
  };

  const clear = () => {
    at = null;
    if (!root) return;
    cursor.style.opacity = '0';
    outline.style.opacity = '0';
    // Once faded, nothing of the overlay stays in the page unless the picker still shows its box.
    clearTimeout(fade);
    fade = setTimeout(() => {
      if (!hovered) host.remove();
    }, 250);
  };

  // What the overlay is doing now, for a test to read: the page learns nothing it could not see.
  const state = () =>
    root && cursor.style.opacity === '1'
      ? {
          at,
          moveMs: parseFloat(getComputedStyle(cursor).transitionDuration) * 1000,
          easing: getComputedStyle(cursor).transitionTimingFunction,
          outlineMs: parseFloat(getComputedStyle(outline).transitionDuration) * 1000,
          label: bubble.textContent,
          bubble: (({ left, top, right, bottom }) => ({ left, top, right, bottom }))(bubble.getBoundingClientRect()),
          viewport: [innerWidth, innerHeight],
          drawn: (({ left, top }) => [left, top])(cursor.getBoundingClientRect()),
        }
      : null;

  // The page's own scripts can't reach what these keep: they were taken before it ran.
  const queryAll = Document.prototype.querySelectorAll;
  const boxOf = Element.prototype.getBoundingClientRect;
  const measure = (selectors, fromPage) => {
    const out = [];
    for (const selector of Array.isArray(selectors) ? selectors.slice(0, 8) : []) {
      let found = [];
      try {
        found = queryAll.call(document, String(selector));
      } catch {}
      const item = { matches: found.length };
      if (found.length === 1) {
        const r = boxOf.call(found[0]);
        item.x = r.left + (fromPage ? scrollX : 0);
        item.y = r.top + (fromPage ? scrollY : 0);
        item.w = r.width;
        item.h = r.height;
      }
      out.push(item);
    }
    return out;
  };

  window.__zoesDesign = Object.freeze({
    pointer,
    measure,
    clear,
    state,
    suspend: () => {
      suspended = true;
      if (host) host.style.setProperty('display', 'none', 'important');
    },
    resume: () => {
      suspended = false;
      if (host) host.style.setProperty('display', 'initial', 'important');
    },
    suspended: () => suspended,
  });

  const settled = async () => {
    try {
      await document.fonts?.ready;
      await Promise.all([...document.images].map((i) => i.decode().catch(() => {})));
    } catch {}
    // A page nobody sees (a capture off the window) gets no animation frames, so a timer bounds the wait.
    await new Promise((done) => {
      setTimeout(done, 120);
      requestAnimationFrame(() => requestAnimationFrame(done));
    });
    post({ kind: 'ready', width: innerWidth, height: innerHeight });
  };
  document.readyState === 'complete' ? settled() : addEventListener('load', settled, { once: true });
}
