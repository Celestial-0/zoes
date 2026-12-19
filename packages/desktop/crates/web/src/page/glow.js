// The overlay over a page an agent drives: a glow around it and a pill saying who has the page, with Take over (Hand
// back) and Stop. The user's own press or key dims the glow. Input the agent sends reads as trusted on some engines,
// so it is sent while `acting`, which the dimming ignores and the pill lets through.
(mode, st) => {
    const key = Symbol.for('zoes.browser.glow');
    const BLUE = st.accent, PITCH = 14, SINE = 'cubic-bezier(0.37,0,0.63,1)', DARK_BELOW = 115;
    const rnd = (a, b) => a + Math.random() * (b - a);

    function create() {
        const host = document.createElement('div');
        // Out of the page's accessibility tree, where an agent's snapshot would find the pill.
        host.setAttribute('aria-hidden', 'true');
        host.style.cssText = 'position:fixed!important;inset:0!important;margin:0!important;pointer-events:none!important;z-index:2147483646!important;opacity:0';
        const root = host.attachShadow({mode:'closed'});
        // Inline styles only: a page's CSP can refuse a <style>, but not the CSSOM.
        const el = (tag, css, parent) => {
            const e = document.createElement(tag);
            e.style.cssText = css;
            parent.append(e);
            return e;
        };
        const glow = el('div', `position:absolute;inset:0;pointer-events:none;border-radius:${st.radius}px;overflow:hidden;transition:opacity 200ms ease-out`, root);
        const layer = (css) => el('div', 'position:absolute;inset:0;pointer-events:none;border-radius:inherit;' + css, glow);
        const grid = layer('background-size:14px 14px');
        grid.style.maskImage = grid.style.webkitMaskImage = 'radial-gradient(ellipse at center,rgba(0,0,0,.35) 30%,#000 100%)';
        const s = {host, glow, grid, flow: layer('overflow:hidden'), sparks: layer('overflow:hidden'), rim: layer(''), acting: false, moving: false};
        s.pill = pill(el, root);
        // Thin scroll bars while the agent drives, so the page's own don't cover the glow's edge. A constructed sheet,
        // which a page's CSP doesn't refuse.
        s.sheet = new CSSStyleSheet();
        s.sheet.replaceSync('::-webkit-scrollbar{width:6px;height:6px;background:transparent}::-webkit-scrollbar-thumb{background:rgba(128,128,128,.45);border-radius:3px}::-webkit-scrollbar-track,::-webkit-scrollbar-corner{background:transparent}');
        const stepIn = event => { if (event.isTrusted && !s.acting) dim(s); };
        for (const name of ['pointerdown', 'keydown', 'paste']) addEventListener(name, stepIn, {capture: true, passive: true});
        // The blobs are laid out for the viewport they started in.
        addEventListener('resize', () => { if (s.moving) { stop(s); start(s); } }, {passive: true});
        return s;
    }

    function pill(el, root) {
        const post = window.ipc && window.ipc.postMessage.bind(window.ipc);
        const font = 'font:500 13px/1.25 system-ui,-apple-system,"Segoe UI",sans-serif;letter-spacing:0;text-transform:none';
        const box = el('div', `position:absolute;left:50%;bottom:16px;transform:translateX(-50%);width:max-content;display:flex;align-items:center;gap:10px;
            max-width:calc(100% - 32px);box-sizing:border-box;padding:7px 8px 7px 14px;border-radius:14px;background:rgba(22,23,26,.94);color:#fff;
            box-shadow:0 0 0 .5px rgba(255,255,255,.12),0 10px 30px rgba(0,0,0,.35);pointer-events:auto;cursor:default;user-select:none;${font}`, root);
        const ring = el('div', 'flex:none;width:16px;height:16px;box-sizing:border-box;border-radius:50%;border:2px solid rgba(255,255,255,.25);border-top-color:#fff', box);
        const text = el('div', 'flex:0 1 auto;min-width:0;margin-right:6px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-weight:600', box);
        const button = (label, color, message) => {
            const b = el('button', `flex:none;height:30px;padding:0 12px;margin:0;border:0;border-radius:9px;background:rgba(255,255,255,.1);color:${color};cursor:pointer;${font}`, box);
            b.type = 'button';
            b.tabIndex = -1;
            b.textContent = label;
            b.addEventListener('pointerenter', () => { b.style.background = 'rgba(255,255,255,.16)'; });
            b.addEventListener('pointerleave', () => { b.style.background = 'rgba(255,255,255,.1)'; });
            b.addEventListener('click', e => { if (e.isTrusted && post) post(typeof message === 'function' ? message() : message); });
            return b;
        };
        const p = {box, ring, text, taken: false};
        p.take = button('Take over', '#fff', () => p.taken ? 'zoes:handback' : 'zoes:take');
        button('Stop', '#ff9592', 'zoes:stop');
        // The page under the pill never hears its clicks.
        for (const name of ['pointerdown', 'pointerup', 'click', 'mousedown', 'mouseup']) box.addEventListener(name, e => e.stopPropagation());
        return p;
    }

    function label(s, still) {
        const p = s.pill;
        p.taken = st.taken;
        p.text.textContent = st.taken ? "You're in control" : (st.recording ? '\u25cf Recording \u00b7 ' : '') + 'Agent is in control';
        p.text.style.color = st.taken ? '#a1a1a1' : '#fff';
        p.take.textContent = st.taken ? 'Hand back' : 'Take over';
        // The agent's own clicks, trusted on some engines, pass through the pill to the page.
        p.box.style.pointerEvents = st.acting ? 'none' : 'auto';
        const spin = !st.taken && !still;
        p.ring.style.opacity = st.taken ? '.5' : '1';
        if (spin && !p.spin) p.spin = p.ring.animate([{transform: 'rotate(0)'}, {transform: 'rotate(1turn)'}], {duration: 900, iterations: Infinity});
        if (!spin && p.spin) { p.spin.cancel(); p.spin = null; }
    }

    function pageIsDark() {
        const ink = document.createElement('canvas').getContext('2d', {willReadFrequently: true});
        const opaque = css => {
            ink.clearRect(0, 0, 1, 1);
            ink.fillStyle = 'transparent';
            ink.fillStyle = css;
            ink.fillRect(0, 0, 1, 1);
            const [r, g, b, a] = ink.getImageData(0, 0, 1, 1).data;
            return a > 127 && [r, g, b];
        };
        // A body shorter than the viewport still paints all of it.
        for (const el of [...document.elementsFromPoint(innerWidth / 2, innerHeight / 2), document.body].filter(Boolean)) {
            const style = getComputedStyle(el);
            const rgb = opaque(style.backgroundColor) || opaque(style.backgroundImage.match(/(?:rgba?|hsla?|oklch|oklab|lab|lch|color)\([^)]*\)/)?.[0]);
            if (rgb) return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] < DARK_BELOW;
        }
        // No background at all: the canvas takes the page's colour scheme.
        const scheme = getComputedStyle(document.documentElement).colorScheme;
        return scheme.includes('dark') && (!scheme.includes('light') || matchMedia('(prefers-color-scheme: dark)').matches);
    }

    function paint(s, still, calm) {
        s.dark = pageIsDark();
        s.spark = s.dark ? '255,255,255' : BLUE;
        s.grid.style.display = calm ? 'none' : '';
        s.grid.style.backgroundImage = `radial-gradient(${s.dark ? 'rgba(255,255,255,.07)' : `rgba(${BLUE},.16)`} 1px,transparent 1.5px)`;
        s.rim.style.boxShadow = still
            ? `inset 0 0 0 1.5px rgba(${BLUE},.9),inset 0 0 18px 3px rgba(${BLUE},.6),inset 0 0 80px 14px rgba(${BLUE},.28)`
            : `inset 0 0 0 1.5px rgba(${BLUE},.9),inset 0 0 14px 2px rgba(${BLUE},.55)`;
    }

    function blob(s, edge) {
        const el = document.createElement('i');
        el.style.cssText = `position:absolute;left:0;top:0;border-radius:50%;will-change:transform;background:radial-gradient(closest-side,rgba(${BLUE},.85),rgba(${BLUE},.45) 40%,rgba(${BLUE},0))`;
        s.flow.append(el);
        const along = edge === 't' || edge === 'b';
        const W = innerWidth, H = innerHeight, len = (along ? W : H) * rnd(.35, .6), deep = Math.min(W, H) * rnd(.09, .16);
        el.style.width = (along ? len : deep * 2) + 'px';
        el.style.height = (along ? deep * 2 : len) + 'px';
        const at = () => {
            const p = rnd(-.2, 1.2) * (along ? W : H) - len / 2, k = rnd(.6, 1.15);
            return along ? `translate(${p}px,${edge === 't' ? -deep : H - deep}px) scale(1,${k})`
                : `translate(${edge === 'l' ? -deep : W - deep}px,${p}px) scale(${k},1)`;
        };
        let from = at();
        const step = () => {
            if (!s.moving || !el.isConnected) return;
            const to = at();
            el.animate([{transform: from}, {transform: to}], {duration: rnd(2600, 5200), easing: SINE, fill: 'forwards'}).onfinish = step;
            from = to;
        };
        step();
    }

    function spark(s) {
        if (document.hidden || s.host.style.display === 'none') return;
        const W = innerWidth, H = innerHeight, n = Math.round(rnd(4, 9)), size = n * PITCH, dpr = devicePixelRatio || 1;
        let x = rnd(0, W - size), y = rnd(0, H - size);
        if (Math.random() < .7) {
            const band = Math.min(W, H) * .22, side = Math.floor(rnd(0, 4));
            if (side === 0) y = rnd(0, band);
            else if (side === 1) y = rnd(H - band - size, H - size);
            else if (side === 2) x = rnd(0, band);
            else x = rnd(W - band - size, W - size);
        }
        x = Math.round(x / PITCH) * PITCH;
        y = Math.round(y / PITCH) * PITCH;
        const c = document.createElement('canvas');
        c.width = c.height = Math.round(size * dpr);
        c.style.cssText = `position:absolute;left:${x}px;top:${y}px;width:${size}px;height:${size}px;opacity:0`;
        const g = c.getContext('2d');
        g.scale(dpr, dpr);
        for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) {
            const d = Math.hypot(i - (n - 1) / 2, j - (n - 1) / 2) / (n / 2);
            if (d > 1 || Math.random() > .5 * (1.2 - d)) continue;
            g.fillStyle = `rgba(${s.spark},${rnd(.45, 1).toFixed(2)})`;
            g.beginPath();
            g.arc(i * PITCH + PITCH / 2, j * PITCH + PITCH / 2, 1.25, 0, 7);
            g.fill();
        }
        s.sparks.append(c);
        c.animate([{opacity: 0}, {opacity: 1, offset: .35}, {opacity: 0}], {duration: rnd(1400, 2600), easing: 'ease-in-out'}).onfinish = () => c.remove();
    }

    function start(s) {
        s.moving = true;
        for (const edge of 'tblr') for (let i = 0; i < 3; i++) blob(s, edge);
        s.timer = setInterval(() => spark(s), 180);
    }

    function stop(s) {
        s.moving = false;
        clearInterval(s.timer);
        s.flow.replaceChildren();
        s.sparks.replaceChildren();
    }

    function unlight(s) {
        s.lit = false;
        const pointer = window[Symbol.for('zoes.browser.pointer')];
        if (pointer) pointer.spot.style.display = 'none';
    }

    // The glow goes out; the pill stays.
    function dim(s) {
        unlight(s);
        s.glow.style.opacity = '0';
        stop(s);
    }

    function fadeOut(s) {
        unlight(s);
        clearTimeout(s.hide);
        s.host.style.transition = 'opacity 200ms ease-out';
        s.host.style.opacity = '0';
        s.hide = setTimeout(() => {
            stop(s);
            s.pill.spin?.cancel();
            s.pill.spin = null;
            s.host.remove();
            document.adoptedStyleSheets = document.adoptedStyleSheets.filter(sheet => sheet !== s.sheet);
        }, 200);
    }

    let state = window[key];
    if (!state) {
        if (mode !== 'show') return {};
        state = window[key] = create();
    }
    state.acting = st.acting;
    const {host} = state;
    if (mode === 'hold') {
        host.style.display = 'none';
        unlight(state);
        return {};
    }
    clearTimeout(state.hide);
    if (mode === 'off') {
        fadeOut(state);
        return {};
    }
    host.style.display = '';
    if (!host.isConnected) {
        if (!document.documentElement) return {};
        document.documentElement.append(host);
        if (!document.adoptedStyleSheets.includes(state.sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, state.sheet];
        host.getBoundingClientRect(); // Force a reflow so the fade-in transition runs.
    }
    host.style.transition = 'opacity 400ms cubic-bezier(0.23,1,0.32,1)';
    host.style.opacity = '1';
    // Reduced motion leaves only the rim and its band. Offscreen, each animated step is a frame the app redraws, so the
    // glow holds still there but keeps its grid and the pointer's light.
    const calm = st.reduced || matchMedia('(prefers-reduced-motion: reduce)').matches;
    const still = calm || st.offscreen;
    label(state, still);
    if (!st.lit || st.native) {
        dim(state);
        return {};
    }
    state.glow.style.opacity = '1';
    state.lit = !calm;
    paint(state, still, calm);
    if (still) stop(state);
    else if (!state.moving) start(state);
    return {};
}
