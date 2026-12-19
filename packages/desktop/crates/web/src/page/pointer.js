// The in-page pointer is part of the recording. It has no hit box, focus or text.
(el, x, y, commit, reduced, click) => {
    const key = Symbol.for('zoes.browser.pointer');
    let state = window[key];
    if (commit && (!state || state.target !== el)) return {error: 'Control changed. Take a fresh snapshot.'};
    const still = reduced || matchMedia('(prefers-reduced-motion: reduce)').matches;
    const translate = (x, y) => 'translate3d(' + x + 'px,' + y + 'px,0)';
    if (!state) {
        const host = document.createElement('div');
        host.setAttribute('aria-hidden', 'true');
        host.inert = true;
        host.style.cssText = 'all:initial!important;position:fixed!important;inset:0 auto auto 0!important;width:0!important;height:0!important;pointer-events:none!important;z-index:2147483647!important';
        const root = host.attachShadow({mode:'closed'});
        const cursor = document.createElement('div');
        cursor.style.cssText = 'position:absolute;left:0;top:0;pointer-events:none;opacity:0';
        const spot = document.createElement('div');
        spot.style.cssText = 'position:absolute;left:-90px;top:-90px;width:180px;height:180px;border-radius:50%;pointer-events:none';
        spot.style.maskImage = spot.style.webkitMaskImage = 'radial-gradient(closest-side,#000 15%,transparent)';
        const ring = document.createElement('div');
        ring.style.cssText = 'position:absolute;left:-15px;top:-15px;width:26px;height:26px;border:2px solid #ae86ff;box-shadow:0 0 0 1px #fff9;border-radius:50%;opacity:0';
        const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
        svg.setAttribute('viewBox','0 0 24 28');
        svg.style.cssText = 'position:absolute;left:-2px;top:-2px;width:22px;height:26px;filter:drop-shadow(0 1px 2px #24124666);transform-origin:2px 2px';
        const path = document.createElementNS(svg.namespaceURI,'path');
        path.setAttribute('d','M2 2 L21 14 Q22 15 20 15.5 L13 16.5 L9 24 Q8 25 7.5 23 Z');
        path.setAttribute('fill','#8952ec');
        path.setAttribute('stroke','#fff');
        path.setAttribute('stroke-width','1.8');
        path.setAttribute('stroke-linejoin','round');
        svg.append(path);
        const label = document.createElement('div');
        label.textContent = 'Browsing the web';
        label.style.cssText = 'position:absolute;left:20px;top:22px;white-space:nowrap;padding:5px 11px;border-radius:999px;font:500 12px/1.3 -apple-system,system-ui,sans-serif;color:#f2f2f3;background:rgba(36,36,40,.86);box-shadow:0 0 0 1px rgba(255,255,255,.12),0 2px 8px rgba(0,0,0,.25)';
        cursor.append(spot, ring, svg, label);
        root.append(cursor);
        state = window[key] = {host, cursor, spot, ring, svg, x:innerWidth/2, y:innerHeight/2};
    }
    const {host, cursor, spot, ring, svg} = state;
    clearTimeout(state.hide);
    clearTimeout(state.remove);
    if (!host.isConnected) {
        cursor.style.transform = translate(Math.min(state.x, innerWidth), Math.min(state.y, innerHeight));
        document.documentElement.append(host);
        cursor.getBoundingClientRect(); // Establish the starting transform before transitioning.
    }
    const distance = Math.hypot(state.x - x, state.y - y);
    const ms = still || commit || distance < 2 ? 0 : distance < 100 ? 200 : 250;
    cursor.style.transition = 'transform ' + ms + 'ms ease-in-out, opacity 150ms cubic-bezier(0.23,1,0.32,1)';
    cursor.style.transform = translate(x, y);
    const glow = window[Symbol.for('zoes.browser.glow')];
    spot.style.display = glow?.lit ? '' : 'none';
    if (glow?.lit) {
        const grid = n => ((90 - n) % 14 + 14) % 14 + 'px';
        spot.style.background = `radial-gradient(closest-side,${glow.dark ? 'rgba(255,255,255,.14)' : 'rgba(56,128,246,.1)'},transparent),` +
            `radial-gradient(rgba(${glow.spark},.55) 1px,transparent 1.5px) ${grid(x)} ${grid(y)}/14px 14px`;
    }
    cursor.style.opacity = '1';
    state.x = x;
    state.y = y;
    state.target = ms ? el : null;
    state.hide = setTimeout(() => {
        cursor.style.opacity = '0';
        state.target = null;
        state.remove = setTimeout(() => host.remove(), 150);
    }, 1000);
    if (ms) return {moveMs: ms};
    if (click) {
        const easing = 'cubic-bezier(0.23,1,0.32,1)';
        if (!still) svg.animate([{transform:'scale(0.9)'},{transform:'scale(1)'}], {duration:160,easing});
        const frames = still ? [{opacity:1},{opacity:0}] :
            [{opacity:1, transform:'scale(0.9)'},{opacity:0, transform:'scale(1.5)'}];
        ring.animate(frames, {duration:250, easing:'ease-out'});
    }
}
