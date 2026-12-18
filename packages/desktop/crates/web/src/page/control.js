// Arguments are JSON data. Keep references to nodes, so a rerender cannot
// silently redirect a click to the new occupant of the same list position.
(args, webkit, point, commit, reduced) => {
    const visible = el => (el.checkVisibility?.({checkOpacity: true, checkVisibilityCSS: true}) ?? (getComputedStyle(el).visibility !== 'hidden')) && el.getClientRects().length;
    if (!args.action) {
        const refs = new Map();
        const controls = [];
        const version = crypto.getRandomValues(new Uint32Array(1))[0].toString(36);
        const query = 'button,a[href],input,select,textarea,[role=button],[role=link],[role=checkbox],[contenteditable=true],[tabindex]';
        for (const el of document.querySelectorAll(query)) {
            if (!visible(el)) continue;
            const ref = version + '-' + (controls.length + 1);
            refs.set(ref, el);
            const name = el.getAttribute('aria-label') || el.labels?.[0]?.innerText || el.innerText || el.placeholder || el.title || el.name || '';
            controls.push({ref, role: el.getAttribute('role') || el.type || el.localName, name: name.trim().slice(0,100), disabled: !!el.disabled});
            if (controls.length === 100) break;
        }
        window.__zoesBrowserRefs = refs;
        return {title: document.title.slice(0,200), ready: document.readyState, width: innerWidth, height: innerHeight,
            text: (document.body?.innerText || '').slice(0,8000), controls};
    }
    if (args.action === 'scroll') {
        window.scrollBy({top: args.delta, behavior: 'instant'});
        return {scrollY};
    }
    let el;
    if (args.ref) {
        el = window.__zoesBrowserRefs?.get(args.ref);
    } else {
        let matches;
        try { matches = document.querySelectorAll(args.selector); } catch { return {error: 'Invalid CSS selector'}; }
        if (matches.length > 1) return {error: 'Selector matched multiple controls'};
        el = matches[0];
    }
    if (!el?.isConnected || !visible(el)) return {error: 'Control missing or hidden. Take a fresh snapshot.'};
    if (el.matches(':disabled,[aria-disabled=true],input[type=file]')) return {error: 'Control unavailable'};
    const hits = ([x, y]) => el.contains(document.elementFromPoint(x, y));
    // The middle, or the first spot where the control shows: a label can sit over part of a link, and a link that
    // wraps has a middle that is none of it.
    const spot = () => {
        const steps = [0.5, 0.25, 0.75, 0.1, 0.9];
        const spots = [el.getBoundingClientRect(), ...el.getClientRects()].flatMap(box => {
            const left = Math.max(0, box.left), top = Math.max(0, box.top);
            const width = Math.min(innerWidth, box.right) - left, height = Math.min(innerHeight, box.bottom) - top;
            return width > 0 && height > 0 ? steps.flatMap(v => steps.map(u => [left + width * u, top + height * v])) : [];
        });
        return {middle: spots[0], open: spots.find(hits)};
    };
    let at = spot();
    // Keep visible controls still. Center offscreen ones away from sticky headers.
    const box = el.getBoundingClientRect();
    if (!commit && (box.top < 0 || box.bottom > innerHeight || box.left < 0 || box.right > innerWidth || !at.open)) {
        el.scrollIntoView({block:'center', inline:'nearest', behavior:'instant'});
        at = spot();
    }
    const click = args.action === 'click';
    if (click && !at.open) return {error: 'Another element covers this control'};
    const [x, y] = at.open ?? at.middle ?? [innerWidth / 2, innerHeight / 2];
    if ((args.action === 'fill' || args.action === 'select') && (el.readOnly || el.type === 'password' || el.autocomplete === 'one-time-code'))
        return {error:'Enter this field manually'};
    const moving = point(el, x, y, commit, reduced, click);
    if (moving) return moving;
    if (click) {
        if (!webkit) return {x, y};
        el.click();
    } else if (args.action === 'press') {
        el.focus();
        if (document.activeElement !== el) return {error:'Cannot focus control'};
        if (webkit) {
            const options = {key: args.key, code: args.key, bubbles: true, cancelable: true};
            if (el.dispatchEvent(new KeyboardEvent('keydown', options))) {
                if (args.key === 'Enter') {
                    if (el.matches('button,a[href],input[type=button],input[type=submit],input[type=reset],input[type=image]')) {
                        el.click();
                    } else if (el instanceof HTMLTextAreaElement && !el.readOnly) {
                        const init = {bubbles:true, inputType:'insertLineBreak'};
                        if (el.dispatchEvent(new InputEvent('beforeinput', {...init, cancelable:true}))) {
                            el.setRangeText('\n', el.selectionStart, el.selectionEnd, 'end');
                            el.dispatchEvent(new InputEvent('input', init));
                        }
                    } else if (el instanceof HTMLInputElement && ['text','search','tel','url','email','password','number'].includes(el.type)) {
                        el.form?.requestSubmit();
                    }
                } else if (args.key === 'Tab') {
                    const controls = [...document.querySelectorAll('input,button,a[href],select,textarea,[tabindex]')]
                        .filter(e => visible(e) && !e.disabled && e.tabIndex >= 0);
                    controls[(controls.indexOf(el)+1) % controls.length]?.focus();
                } else if (el instanceof HTMLSelectElement && ['ArrowDown','ArrowUp'].includes(args.key)) {
                    el.selectedIndex = Math.max(0, Math.min(el.length-1, el.selectedIndex+(args.key === 'ArrowDown' ? 1 : -1)));
                    el.dispatchEvent(new Event('change', {bubbles:true}));
                }
            }
            el.dispatchEvent(new KeyboardEvent('keyup', options));
        }
    } else if (args.action === 'fill' || args.action === 'select') {
        const proto = args.action === 'select' ? HTMLSelectElement.prototype :
            el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        if (!proto.isPrototypeOf(el)) return {error:'Wrong field type'};
        if (el instanceof HTMLSelectElement && !Array.from(el.options).some(o => o.value === args.value)) return {error:'Option not found'};
        el.focus();
        Object.getOwnPropertyDescriptor(proto,'value').set.call(el,args.value);
        el.dispatchEvent(new Event('input', {bubbles:true}));
        el.dispatchEvent(new Event('change', {bubbles:true}));
    } else return {error:'Unsupported action'};
    return {performed:args.action};
}
