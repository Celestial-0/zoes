// Only the private desktop input can supply value. Return fixed metadata, never
// the value, page text or exceptions. A subsequent snapshot invalidates refs.
(origin, ref, value) => {
    try {
        if (location.origin !== origin || !isSecureContext || window !== window.top)
            return {};
        const field = window.__zoesBrowserRefs?.get(ref);
        if (!(field instanceof HTMLInputElement) || field.ownerDocument !== document ||
            !field.isConnected || field.matches(':disabled,[aria-disabled=true]') || field.readOnly ||
            field.closest('[inert]') || field.checkVisibility?.({checkOpacity:true,checkVisibilityCSS:true}) === false)
            return {};
        const type = field.type === 'password' ? 'Password' :
            (['text','tel','number'].includes(field.type) && field.autocomplete === 'one-time-code') ? 'One-time code' : null;
        if (!type) return {};
        const box = field.getBoundingClientRect();
        const x = (Math.max(0,box.left)+Math.min(innerWidth,box.right))/2;
        const y = (Math.max(0,box.top)+Math.min(innerHeight,box.bottom))/2;
        if (!box.width || !box.height || document.elementFromPoint(x,y) !== field) return {};
        if (value === null) return {type};
        if (value.type !== type) return {};
        const probe = document.createElement('input');
        probe.type = field.type;
        probe.value = value.text;
        if (probe.value !== value.text) return {};
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(field, value.text);
        if (field.value !== value.text) return {};
        field.dispatchEvent(new Event('input',{bubbles:true}));
        field.dispatchEvent(new Event('change',{bubbles:true}));
        return {ok:true};
    } catch { return {}; }
}
