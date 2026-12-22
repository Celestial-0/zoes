// Runs before the document, in the page. It takes no command the page could give. `token` ties each report to this
// page instance; `mode` is 'select' or 'preview'.
(token, mode) => {
  if (window.__zoesDesign) return;
  // wry defines `window.ipc` (frozen) after this script is added, so it is read when a message is sent.
  const post = (message) => window.ipc?.postMessage(JSON.stringify({ t: token, ...message }));
  const VIOLET = '#8175f7';
  const EASING = 'cubic-bezier(.77,0,.175,1)';
  const IDENT = /^[A-Za-z_][A-Za-z0-9_-]{0,63}$/;
  const flatten = (text) => Array.from(String(text ?? '').replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ').replace(/\s+/g, ' ').trim());
  const cut = (text, max) => {
    const flat = flatten(text);
    return flat.length > max ? flat.slice(0, max - 1).join('') + '…' : flat.join('');
  };

  let host = null;
  let root = null;
  let box = null;
  let tip = null;
  let picked = null;
  let badge = null;
  let cursor = null;
  let outline = null;
  let bubble = null;
  let suspended = false;
  let hovered = null;
  let selected = null;
  let at = null;
  let aimed = null;
  let scale = 1;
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
    // `--u` is one pixel of the screen, whatever the page is scaled by, so what is drawn over it keeps its size.
    root.innerHTML = `<style>
      *{pointer-events:none;box-sizing:border-box}
      .box,.mark{position:fixed;outline-style:solid;outline-color:${VIOLET}}
      .box{outline-width:calc(1px*var(--u));display:none}
      .mark{outline-width:calc(2px*var(--u));background:rgba(129,117,247,.07)}
      .mark i{position:absolute;width:calc(8px*var(--u));height:calc(8px*var(--u));margin:calc(-5px*var(--u));background:#fff;border:calc(1px*var(--u)) solid ${VIOLET}}
      .mark i:nth-child(1){left:0;top:0}
      .mark i:nth-child(2){right:0;top:0}
      .mark i:nth-child(3){right:0;bottom:0}
      .mark i:nth-child(4){left:0;bottom:0}
      .picked{display:none}
      .outline{opacity:0}
      .tip{position:fixed;background:${VIOLET};color:#fff;font:600 11px/16px -apple-system,system-ui,sans-serif;font-variant-numeric:tabular-nums;padding:1px 6px;border-radius:5px;white-space:nowrap;transform:scale(var(--u));transform-origin:0 0;display:none}
      .cursor{position:fixed;left:0;top:0;opacity:0}
      .arrow{position:absolute;left:0;top:0;transform:scale(var(--u));transform-origin:0 0;filter:drop-shadow(0 2px 3px #0004)}
      .arrow svg{position:absolute;left:-2px;top:-2px;width:26px;height:28px;overflow:visible}
      .bubble{position:absolute;white-space:nowrap;padding:4px 10px;border-radius:4px 12px 12px 12px;font:600 12px/16px -apple-system,system-ui,sans-serif;color:#fff;background:#6557da}
    </style>
    <div class="box"></div><div class="mark outline"><i></i><i></i><i></i><i></i></div>
    <div class="mark picked"><i></i><i></i><i></i><i></i></div><div class="tip badge"></div><div class="tip name"></div>
    <div class="cursor"><div class="arrow"><svg viewBox="0 0 26 28"><path d="M2 2L23 16L13 17L8 26Z" fill="#7062e6" stroke="#fff" stroke-width="1.45"/></svg><div class="bubble"></div></div></div>`;
    host.style.setProperty('--u', 1 / scale);
    box = root.querySelector('.box');
    tip = root.querySelector('.name');
    picked = root.querySelector('.picked');
    badge = root.querySelector('.badge');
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

  const sized = (r) => Math.round(r.width) + ' × ' + Math.round(r.height);

  // Puts a label of the screen's own size by a box, inside the viewport.
  const beside = (node, r, text, below) => {
    const u = 1 / scale;
    node.textContent = text;
    node.style.display = 'block';
    const [w, h] = [node.offsetWidth * u, node.offsetHeight * u];
    const [over, under] = [r.top - h - 6 * u, r.bottom + 8 * u];
    const top = below ? (under + h <= innerHeight ? under : over) : over >= 0 ? over : under;
    node.style.left = Math.min(Math.max(0, below ? r.left + (r.width - w) / 2 : r.left), Math.max(0, innerWidth - w)) + 'px';
    node.style.top = Math.min(Math.max(0, top), Math.max(0, innerHeight - h)) + 'px';
  };

  const hover = (el) => {
    hovered = el;
    if (!el && !root) return;
    ensure();
    if (!el || el === selected) {
      box.style.display = tip.style.display = 'none';
      return;
    }
    const r = el.getBoundingClientRect();
    place(r, box);
    box.style.display = 'block';
    beside(tip, r, tagOf(el) + '  ' + sized(r), false);
  };

  const select = (el) => {
    selected = el?.isConnected ? el : null;
    if (!selected && !root) return;
    ensure();
    if (!selected) {
      picked.style.display = badge.style.display = 'none';
      return;
    }
    const r = selected.getBoundingClientRect();
    place(r, picked);
    picked.style.display = 'block';
    beside(badge, r, sized(r), true);
  };

  // The viewport is the device's whatever the system's scrollbar setting, so a page lays out at the width it is shown at.
  const chrome = () => {
    const style = document.createElement('style');
    style.textContent = '::-webkit-scrollbar{display:none}' + (mode === 'select' ? '*{cursor:default!important}' : '') +
      ':root[data-zoes-hand],:root[data-zoes-hand] *{cursor:grab!important}:root[data-zoes-hand=on],:root[data-zoes-hand=on] *{cursor:grabbing!important}';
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

  // A page's own scripts can dispatch events too, and only Preview runs them, so there only the user's count.
  const heard = (e) => e.isTrusted || mode === 'select';
  const take = (e) => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  let hand = false;
  let space = false;
  let drag = null;
  let dragged = false;

  const grip = () => {
    const held = hand || space || drag;
    held ? document.documentElement.setAttribute('data-zoes-hand', drag ? 'on' : '') : document.documentElement.removeAttribute('data-zoes-hand');
    if (held) hover(null);
  };
  const zoom = (e, by) => post({ kind: 'zoom', x: e.clientX, y: e.clientY, by: Math.min(Math.max(by, 0.25), 4) });

  addEventListener('wheel', (e) => {
    if (!heard(e) || !(e.metaKey || e.ctrlKey)) return;
    take(e);
    if (e.deltaY) zoom(e, Math.exp(-e.deltaY * 0.01));
  }, { capture: true, passive: false });

  let pinched = 1;
  addEventListener('gesturestart', (e) => {
    if (!heard(e)) return;
    take(e);
    pinched = 1;
  }, { capture: true, passive: false });
  addEventListener('gesturechange', (e) => {
    if (!heard(e)) return;
    take(e);
    if (!(e.scale > 0) || e.scale === pinched) return;
    zoom(e, e.scale / pinched);
    pinched = e.scale;
  }, { capture: true, passive: false });
  addEventListener('gestureend', (e) => heard(e) && take(e), { capture: true, passive: false });

  const grabs = (e) => e.button === 1 || (e.button === 0 && (hand || space));
  addEventListener('pointerdown', (e) => {
    if (!heard(e)) return;
    post({ kind: 'press' });
    if (grabs(e)) e.stopImmediatePropagation();
  }, true);
  addEventListener('mousedown', (e) => {
    dragged = false;
    if (!heard(e) || !grabs(e)) return;
    take(e);
    drag = { x: e.screenX, y: e.screenY };
    dragged = true;
    grip();
  }, true);
  addEventListener('mousemove', (e) => {
    if (!drag || !heard(e)) return;
    take(e);
    const [dx, dy] = [e.screenX - drag.x, e.screenY - drag.y];
    drag = { x: e.screenX, y: e.screenY };
    if (dx || dy) post({ kind: 'pan', dx, dy });
  }, true);
  const drop = (e) => {
    if (!drag || !heard(e)) return;
    take(e);
    drag = null;
    grip();
  };
  addEventListener('mouseup', drop, true);
  // The click a drag ends in is not the page's.
  for (const type of ['click', 'auxclick']) {
    addEventListener(type, (e) => heard(e) && dragged && take(e), true);
  }

  const typing = (e) => {
    const el = e.target instanceof Element ? e.target : null;
    return !!el && (el.isContentEditable || !!el.closest('input,textarea,select,[contenteditable]'));
  };
  const pressable = (e) => e.target instanceof Element && !!e.target.closest('a,button,summary,audio,video,[tabindex],[role]');
  const hold = (down) => {
    if (space !== down) post({ kind: 'hold', down });
    space = down;
    grip();
  };
  const SCALE = { '=': 'in', '+': 'in', '-': 'out', _: 'out', 0: 'fit', 1: 'actual' };
  const TOOL = { v: 'select', h: 'hand', p: 'preview' };
  addEventListener('keydown', (e) => {
    if (!heard(e)) return;
    const command = e.metaKey && !e.ctrlKey && !e.altKey;
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
    const key = command ? SCALE[e.key] : mode === 'select' && plain && !typing(e) ? TOOL[e.key.toLowerCase()] : undefined;
    if (key) {
      take(e);
      if (!e.repeat || command) post({ kind: 'key', key });
    } else if (e.key === ' ' && plain && !typing(e) && (mode === 'select' || !pressable(e))) {
      // Stops the page scrolling under the hand; in Preview its own scripts still hear the key.
      e.preventDefault();
      if (!e.repeat) hold(true);
    }
  }, true);
  // Space may have gone down with the keys in the app, and come up here once a press brought them to the page.
  addEventListener('keyup', (e) => {
    if (heard(e) && e.key === ' ' && !typing(e)) {
      space = false;
      post({ kind: 'hold', down: false });
      grip();
    }
  }, true);
  addEventListener('blur', () => space && hold(false));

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
      const el = hand || space ? null : target(e);
      if (!el) return;
      const selector = selectorFor(el);
      const r = el.getBoundingClientRect();
      if (!selector || !(r.width > 0 && r.height > 0)) return;
      post({ kind: 'pick', selector, n: document.querySelectorAll(selector).length, label: labelFor(el), tag: tagOf(el), text: flatten(el.innerText).slice(0, 40).join(''), truncated: flatten(el.innerText).length > 40, px: parseFloat(getComputedStyle(el).fontSize) || 0, x: r.left, y: r.top, w: r.width, h: r.height });
      select(el);
      hover(el);
    }, true);
    addEventListener('mousemove', (e) => {
      const el = on && !hand && !space ? target(e) : null;
      if (el && el !== hovered) hover(el);
    }, true);
    document.addEventListener('mouseleave', () => hover(null));
    addEventListener('keydown', (e) => {
      if (on && e.key === 'Escape' && swallow(e)) {
        // The first Esc drops what is picked, and the app hears it as the same key.
        on = !!selected;
        select(null);
        hover(null);
        post({ kind: 'ended' });
      }
    }, true);
  }

  // Keeps what is drawn on the elements it was drawn on. The agent's box has no element, only where the page was then.
  const redraw = () => {
    if (hovered) hover(hovered);
    if (selected) select(selected);
    if (aimed) aim();
  };
  addEventListener('scroll', redraw, { capture: true, passive: true });
  addEventListener('resize', redraw);

  // Where the agent's box and its pointer are now: by the box's lower right, inside the viewport.
  const aim = () => {
    const [x, y] = [aimed.x + aimed.sx - scrollX, aimed.y + aimed.sy - scrollY];
    place({ left: x, top: y, width: aimed.w, height: aimed.h }, outline);
    const u = 1 / scale;
    const px = Math.min(Math.max(x + aimed.w * 0.86, 0), innerWidth - 2 * u);
    const py = Math.min(Math.max(y + aimed.h * 0.78, 0), innerHeight - 2 * u);
    at = [px, py];
    cursor.style.transform = 'translate3d(' + px + 'px,' + py + 'px,0)';
    const left = px + (bubble.offsetWidth + 20) * u > innerWidth;
    const up = py + 48 * u > innerHeight;
    Object.assign(bubble.style, { left: left ? 'auto' : '19px', right: left ? '6px' : 'auto', top: up ? 'auto' : '22px', bottom: up ? '6px' : 'auto' });
  };

  const pointer = (spec) => {
    const x = Number(spec.x), y = Number(spec.y), w = Number(spec.w), h = Number(spec.h);
    if (![x, y, w, h].every(Number.isFinite) || w <= 0 || h <= 0) return;
    ensure();
    clearTimeout(fade);
    const still = spec.reduced === true || matchMedia('(prefers-reduced-motion: reduce)').matches;
    const from = aimed && getComputedStyle(cursor).transform;
    aimed = { x, y, w, h, sx: scrollX, sy: scrollY };
    bubble.textContent = cut(spec.name, 40) || 'Agent';
    cursor.style.opacity = '1';
    cursor.style.transition = 'none';
    if (from && !still) {
      cursor.style.transform = from;
      cursor.getBoundingClientRect();
      cursor.style.transition = 'transform 300ms ' + EASING;
    }
    aim();
    outline.style.transition = still ? 'none' : 'opacity 150ms ease-out';
    outline.style.opacity = '1';
  };

  const clear = () => {
    at = aimed = null;
    if (!root) return;
    cursor.style.opacity = '0';
    outline.style.opacity = '0';
    clearTimeout(fade);
    fade = setTimeout(() => {
      if (!hovered && !selected) host.remove();
    }, 250);
  };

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

  /*PROBE*/

  window.__zoesDesign = Object.freeze({
    pointer,
    measure,
    clear,
    // How far the app scales the page, and whether a drag is the hand's.
    scaled: (by) => {
      if (!(by > 0) || by === scale) return;
      scale = by;
      if (host) host.style.setProperty('--u', 1 / scale);
      redraw();
    },
    grip: (on) => {
      hand = on === true;
      grip();
    },
    select: (selector) => {
      const found = queryAll.call(document, String(selector));
      if (found.length === 1) select(found[0]);
    },
    deselect: () => {
      select(null);
      if (hovered) hover(hovered);
    },
    ...probe,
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
