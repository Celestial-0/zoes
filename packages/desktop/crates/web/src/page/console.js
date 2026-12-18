(() => {
    if (window !== window.top) return;
    const messages = [];
    Object.defineProperty(window, '__zoesBrowserConsole', {value: messages});
    const log = (level, message, line = 0) => {
        if (messages.length >= 50) messages.shift();
        messages.push({level, message: String(message).slice(0, 500), line});
    };
    for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
        const original = console[level].bind(console);
        console[level] = (...args) => {
            original(...args);
            log(level, args.map(arg => typeof arg === 'object' ? '[object]' : String(arg)).join(' '));
        };
    }
    addEventListener('error', event => log('error', event.message, event.lineno));
    addEventListener('unhandledrejection', event => log('error', event.reason));
})();
