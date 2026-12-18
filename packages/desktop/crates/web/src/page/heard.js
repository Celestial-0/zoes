// Tells the app the user pressed or typed, so the agent looks again before it goes on. Scripted events don't count.
(() => {
    if (window !== window.top) return;
    const heard = event => { if (event.isTrusted) window.ipc.postMessage('heard'); };
    for (const name of ['pointerdown', 'keydown', 'paste']) addEventListener(name, heard, {capture: true, passive: true});
})();
