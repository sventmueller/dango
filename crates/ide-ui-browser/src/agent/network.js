((RULES) => {
    const handler = window.webkit?.messageHandlers?.agentNetwork;
    if (!handler) return;
    const post = handler.postMessage.bind(handler);
    const LIMIT = 20000;
    const own = { fetch: window.fetch, Request: window.Request, Response: window.Response };
    const frame = Math.random().toString(36).slice(2, 10);
    let count = 0;
    let rules = RULES;

    const cut = (text) => (text.length > LIMIT ? `${text.slice(0, LIMIT)}… (cut, ${text.length} characters)` : text);
    const send = (...parts) => {
        try {
            post(parts.map((part) => String(part ?? '')));
        } catch {
            // A page that broke what this script uses only loses its requests here.
        }
    };
    const listed = (headers) => {
        try {
            return [...new Headers(headers)].map(([name, value]) => `${name}: ${value}`).join('\n').slice(0, LIMIT);
        } catch {
            return '';
        }
    };
    const sent = (body) => {
        if (body === null || body === undefined) return '';
        if (typeof body === 'string' || body instanceof URLSearchParams) return cut(String(body));
        if (body instanceof FormData) return cut([...body].map(([name, value]) => `${name}=${value instanceof File ? `(file ${value.name})` : value}`).join('\n'));
        return `(${Object.prototype.toString.call(body).slice(8, -1)})`;
    };
    const readable = (type) => /json|text|xml|javascript|urlencoded/i.test(type) && !/event-stream/i.test(type);
    const absolute = (url) => {
        try {
            return new URL(url, document.baseURI).href;
        } catch {
            return String(url);
        }
    };
    const matches = (pattern, url) => {
        if (!pattern.includes('*')) return url.includes(pattern);
        const parts = pattern.split('*');
        let at = 0;
        for (const [n, part] of parts.entries()) {
            const found = url.indexOf(part, at);
            if (found < 0 || (n === 0 && found !== 0)) return false;
            at = found + part.length;
        }
        return parts.at(-1) === '' || url.endsWith(parts.at(-1));
    };
    const ruleFor = (method, url) => rules.find((rule) => (!rule.method || rule.method === method) && matches(rule.url, url));
    Object.defineProperty(window, 'agentRules', { value: (next) => (rules = next), enumerable: false });

    const begin = (method, url, headers, body) => {
        const id = `${frame}-${(count += 1)}`;
        send('begin', id, method, url.slice(0, 2000), headers, body);
        const from = performance.now();
        return {
            end: (status, type, told, text, note) => send('end', id, status, Math.round(performance.now() - from), type, told, text, note),
            fail: (why) => send('fail', id, Math.round(performance.now() - from), why),
        };
    };

    if (own.fetch) {
        window.fetch = async function (input, init) {
            const isRequest = input instanceof own.Request;
            const method = String(init?.method ?? (isRequest ? input.method : 'GET')).toUpperCase();
            const url = absolute(isRequest ? input.url : input);
            const call = begin(method, url, listed(init?.headers ?? (isRequest ? input.headers : {})), sent(init?.body));
            const rule = ruleFor(method, url);
            if (rule?.block) {
                call.fail('blocked by browser_mock');
                throw new TypeError('Load failed');
            }
            if (rule) {
                const headers = { 'content-type': rule.type };
                call.end(rule.status, rule.type, listed(headers), cut(rule.body), 'answered by browser_mock');
                return new own.Response([204, 205, 304].includes(rule.status) ? null : rule.body, { status: rule.status, headers });
            }
            let response;
            try {
                response = await own.fetch.apply(this, arguments);
            } catch (error) {
                call.fail(String(error).slice(0, 500));
                throw error;
            }
            const type = response.headers.get('content-type') ?? '';
            const end = (text) => call.end(response.status, type, listed(response.headers), text);
            const large = Number(response.headers.get('content-length')) > 1000000;
            if (readable(type) && !large && response.type !== 'opaque') {
                response.clone().text().then((text) => end(cut(text)), () => end(''));
            } else {
                end('');
            }
            return response;
        };
    }

    const calls = new WeakMap();
    const request = XMLHttpRequest.prototype;
    const { open, send: dispatch, setRequestHeader } = request;
    request.open = function (method, url, ...rest) {
        calls.set(this, { method: String(method).toUpperCase(), url: absolute(url), headers: [], isAsync: rest[0] !== false });
        return open.call(this, method, url, ...rest);
    };
    request.setRequestHeader = function (name, value) {
        calls.get(this)?.headers.push([name, value]);
        return setRequestHeader.call(this, name, value);
    };
    const pretend = (xhr, about, rule) => {
        const set = (values) => {
            for (const [name, value] of Object.entries(values)) Object.defineProperty(xhr, name, { value, configurable: true });
        };
        const tell = (name) => xhr.dispatchEvent(new ProgressEvent(name));
        if (rule.block) {
            set({ readyState: 4, status: 0 });
            xhr.dispatchEvent(new Event('readystatechange'));
            tell('error');
            tell('loadend');
            return;
        }
        const bytes = () => new TextEncoder().encode(rule.body);
        const made = {
            json: () => { try { return JSON.parse(rule.body); } catch { return null; } },
            arraybuffer: () => bytes().buffer,
            blob: () => new Blob([rule.body], { type: rule.type }),
        }[xhr.responseType];
        const isText = ['', 'text'].includes(xhr.responseType);
        set({ readyState: 4, status: rule.status, statusText: '', responseURL: about.url, response: made ? made() : rule.body });
        if (isText) set({ responseText: rule.body });
        set({
            getResponseHeader: (name) => (String(name).toLowerCase() === 'content-type' ? rule.type : null),
            getAllResponseHeaders: () => `content-type: ${rule.type}\r\n`,
        });
        xhr.dispatchEvent(new Event('readystatechange'));
        tell('load');
        tell('loadend');
    };
    request.send = function (body) {
        const about = calls.get(this);
        if (!about) return dispatch.call(this, body);
        const call = begin(about.method, about.url, listed(about.headers), sent(body));
        const rule = ruleFor(about.method, about.url);
        if (rule) {
            if (rule.block) call.fail('blocked by browser_mock');
            else call.end(rule.status, rule.type, `content-type: ${rule.type}`, cut(rule.body), 'answered by browser_mock');
            if (about.isAsync) setTimeout(() => pretend(this, about, rule));
            else pretend(this, about, rule);
            return undefined;
        }
        this.addEventListener('loadend', () => {
            if (!this.status) return call.fail('no answer');
            const type = this.getResponseHeader('content-type') ?? '';
            const text = ['', 'text'].includes(this.responseType) ? this.responseText
                : this.responseType === 'json' ? JSON.stringify(this.response) : '';
            return call.end(this.status, type, this.getAllResponseHeaders().trim().slice(0, LIMIT), readable(type) ? cut(text) : '');
        }, { once: true });
        return dispatch.call(this, body);
    };
})(/*RULES*/);
