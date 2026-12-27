(() => {
    const handler = window.webkit?.messageHandlers?.agentConsole;
    if (!handler) return;
    const post = handler.postMessage.bind(handler);
    const LIMIT = 2000;

    const told = (value) => {
        if (typeof value === 'string') return value;
        if (value instanceof Error) return `${value.name}: ${value.message}${value.stack ? `\n${value.stack}` : ''}`;
        if (value instanceof Element) return value.cloneNode(false).outerHTML;
        if (typeof value === 'object' && value !== null) return JSON.stringify(value) ?? String(value);
        return String(value);
    };
    const send = (level, values) => {
        try {
            const texts = Array.from(values).slice(0, 20).map((value) => {
                try {
                    return told(value);
                } catch {
                    return Object.prototype.toString.call(value);
                }
            });
            post(`${level}\n${texts.join(' ').slice(0, LIMIT + 1)}`);
        } catch {
            // A page that broke what this script uses only loses its messages here.
        }
    };
    for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
        const own = console[level];
        console[level] = function (...values) {
            send(level, values);
            return own.apply(this, values);
        };
    }
    const assert = console.assert;
    console.assert = function (holds, ...values) {
        if (!holds) send('error', ['Assertion failed:', ...values]);
        return assert.call(this, holds, ...values);
    };
    addEventListener('error', (event) => {
        if (event instanceof ErrorEvent) {
            const place = event.filename ? ` (${event.filename}:${event.lineno}:${event.colno})` : '';
            send('error', [`Uncaught ${event.message}${place}`]);
        } else if (event.target instanceof Element) {
            send('error', [`Failed to load ${event.target.src ?? event.target.href ?? event.target.localName}`]);
        }
    }, true);
    addEventListener('unhandledrejection', (event) => send('error', ['Unhandled rejection:', event.reason]));
})();
