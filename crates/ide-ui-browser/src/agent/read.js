const limit = find ? 400000 : Number(room);
const NAME_LIMIT = 200;
const VALUE_LIMIT = 2000;
const OPTION_LIMIT = 30;
const SKIPPED = new Set(['script', 'style', 'noscript', 'template', 'head', 'meta', 'link', 'title', 'datalist', 'defs', 'symbol']);
const ROLES = new Set([
    'button', 'link', 'checkbox', 'radio', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'switch',
    'combobox', 'textbox', 'searchbox', 'slider', 'spinbutton', 'treeitem',
]);
const CONTROLS = 'a[href],button,input:not([type=hidden]),select,textarea,summary,[contenteditable],[onclick],'
    + [...ROLES].map((role) => `[role=${role}]`).join(',');
const BUTTONS = { submit: 'Submit', reset: 'Reset', button: '', image: 'Submit' };

const secrets = (globalThis.agentSecrets ??= new WeakSet());
const sought = start ? globalThis.agentElements?.get(start) : null;
if (start && !sought?.isConnected) return `-no element ${start}; read the page again`;
// A part read by itself keeps the ids of the whole.
const known = new Map(start ? [...globalThis.agentElements].map(([id, node]) => [node, id]) : []);
let elements, lines, current, size, full, fromView, skipped, controlsOnly;

const squeeze = (text) => text.replace(/\s+/g, ' ').trim();
const cut = (text, limit) => (text.length > limit ? `${text.slice(0, limit)}…` : text);
// A page must not pass its own text off as an element of this listing.
const plain = (text) => text.replace(/\[(e\d+)\]/g, '($1)');
const quoted = (text, limit = NAME_LIMIT) => JSON.stringify(plain(cut(squeeze(text), limit)));
const styleOf = (node) => node.ownerDocument.defaultView.getComputedStyle(node);
const parentOf = (node) => node.parentElement ?? node.getRootNode().host ?? null;

function childrenOf(node) {
    if (node.shadowRoot) return [...node.shadowRoot.childNodes];
    if (node.localName === 'slot') {
        const assigned = node.assignedNodes({ flatten: true });
        if (assigned.length) return assigned;
    }
    if (node.localName === 'details' && !node.open) {
        return [...node.children].filter((child) => child.localName === 'summary').slice(0, 1);
    }
    return [...node.childNodes];
}

function textOf(root, limit = NAME_LIMIT) {
    let text = '';
    const visit = (node) => {
        if (text.length > limit * 2) return;
        if (node.nodeType === Node.TEXT_NODE) {
            text += node.data;
            return;
        }
        if (node.nodeType !== Node.ELEMENT_NODE || SKIPPED.has(node.localName)) return;
        const style = styleOf(node);
        if (node !== root) {
            if (style.display === 'none' || style.visibility === 'hidden') return;
            const label = node.getAttribute('aria-label') ?? node.getAttribute('alt');
            if (label) {
                text += ` ${label} `;
                return;
            }
            if (['input', 'select', 'textarea'].includes(node.localName)) return;
        }
        childrenOf(node).forEach(visit);
        if (style.display !== 'inline') text += ' ';
    };
    visit(root);
    return squeeze(text);
}

function add(text) {
    current += current ? text : text.trimStart();
}

function flush() {
    const text = current.trimEnd();
    current = '';
    if (text) push(text);
}

function push(line) {
    if (full) return;
    if (size + line.length + 1 > limit) {
        full = true;
        const room = limit - size;
        if (room > 1 && !line.startsWith('[e')) lines.push(cut(line, room - 1));
        return;
    }
    size += line.length + 1;
    lines.push(line);
}

function isSecret(node) {
    if (node.localName !== 'input') return false;
    const named = `${node.autocomplete} ${node.name} ${node.id}`;
    if (node.type === 'password' || /passw|pwd/i.test(named)) secrets.add(node);
    return secrets.has(node);
}

function inputRole(node) {
    if (node.type in BUTTONS) return 'button';
    if (node.type === 'checkbox' || node.type === 'radio') return node.type;
    if (node.type === 'range') return 'slider';
    if (node.type === 'file') return 'file upload';
    return 'textbox';
}

function roleOf(node, style) {
    const name = node.localName;
    const asked = (node.getAttribute('role') ?? '').trim().split(/\s+/)[0].toLowerCase();
    const role = ROLES.has(asked) ? asked : null;
    if (name === 'input') return node.type === 'hidden' ? null : role ?? inputRole(node);
    if (name === 'select') return node.multiple ? 'listbox' : 'combobox';
    if (name === 'textarea') return role ?? 'textbox';
    if (name === 'button') return role ?? 'button';
    if (name === 'a' && node.hasAttribute('href')) return role ?? 'link';
    if (name === 'summary') return 'button';
    if (role) return role;
    const parent = parentOf(node);
    if (node.isContentEditable && !parent?.isContentEditable) return 'textbox';
    if (node.hasAttribute('onclick')) return 'clickable';
    const pointed = style.cursor === 'pointer' && !['label', 'html', 'body', 'option'].includes(name);
    return pointed && parent && styleOf(parent).cursor !== 'pointer' ? 'clickable' : null;
}

function nameOf(node, isField) {
    const root = node.getRootNode();
    const by = (node.getAttribute('aria-labelledby') ?? '').split(/\s+/).filter(Boolean);
    const candidates = [
        () => by.map((id) => root.getElementById?.(id)).filter(Boolean).map((label) => textOf(label)).join(' '),
        () => node.getAttribute('aria-label'),
        () => [...(node.labels ?? [])].map((label) => textOf(label)).join(' '),
        () => (node.localName === 'input' && node.type in BUTTONS ? node.value || node.alt || BUTTONS[node.type] : ''),
        () => (isField ? '' : textOf(node) || node.querySelector('title')?.textContent),
        () => node.getAttribute('title'),
        () => node.getAttribute('placeholder'),
        () => (isField ? node.getAttribute('name') : ''),
    ];
    for (const candidate of candidates) {
        const name = squeeze(candidate() ?? '');
        if (name) return name;
    }
    return '';
}

function valueOf(node) {
    if (isSecret(node)) return node.value ? ' (password, filled)' : ' (password, empty)';
    if (node.localName === 'select') {
        const options = [...node.options];
        const chosen = options.filter((option) => option.selected).map((option) => option.label).join(', ');
        const shown = options.slice(0, OPTION_LIMIT).map((option) => quoted(option.label, 80)).join(', ');
        const more = options.length > OPTION_LIMIT ? `, and ${options.length - OPTION_LIMIT} more` : '';
        return ` value=${quoted(chosen)} options: ${shown}${more}`;
    }
    if (node.localName === 'input' && (node.type in BUTTONS || ['checkbox', 'radio', 'file'].includes(node.type))) return '';
    if (node.localName === 'input' || node.localName === 'textarea') return ` value=${quoted(node.value, VALUE_LIMIT)}`;
    return node.isContentEditable ? ` value=${quoted(textOf(node, VALUE_LIMIT), VALUE_LIMIT)}` : '';
}

function statesOf(node) {
    const states = [];
    const aria = (name) => node.getAttribute(`aria-${name}`);
    if (node.localName === 'input' && ['checkbox', 'radio'].includes(node.type)) {
        states.push(node.checked ? 'checked' : 'not checked');
    } else if (aria('checked')) {
        states.push(aria('checked') === 'true' ? 'checked' : 'not checked');
    }
    if (aria('selected') === 'true') states.push('selected');
    if (aria('pressed') === 'true') states.push('pressed');
    if (aria('current') && aria('current') !== 'false') states.push('current');
    const open = node.localName === 'summary' ? String(Boolean(node.parentElement?.open)) : aria('expanded');
    if (open) states.push(open === 'true' ? 'expanded' : 'collapsed');
    if (node.matches(':disabled') || aria('disabled') === 'true') states.push('disabled');
    if (node.readOnly) states.push('read-only');
    if (node.required || aria('required') === 'true') states.push('required');
    if (aria('invalid') === 'true') states.push('invalid');
    return states.length ? ` (${states.join(', ')})` : '';
}

function targetOf(node) {
    if (node.localName !== 'a' || !node.hasAttribute('href')) return '';
    const here = node.ownerDocument.defaultView.location.origin;
    const target = node.href.startsWith(`${here}/`) ? node.href.slice(here.length) : node.href;
    return /^javascript:/i.test(target) ? '' : ` -> ${plain(cut(target, NAME_LIMIT))}`;
}

function above(node) {
    if (!fromView || node.ownerDocument !== document) return false;
    const box = node.getBoundingClientRect();
    const gone = box.height > 0 && box.bottom < 0;
    skipped ||= gone;
    return gone;
}

function control(node, role) {
    const isField = ['input', 'select', 'textarea'].includes(node.localName) || Boolean(node.isContentEditable);
    const name = nameOf(node, isField);
    if (!above(node)) {
        const id = known.get(node) ?? `e${elements.size + 1}`;
        flush();
        push(`[${id}] ${role} ${quoted(name)}${valueOf(node)}${statesOf(node)}${targetOf(node)}`);
        if (!full) elements.set(id, node);
    }
    if (isField) return;
    const long = textOf(node).length > NAME_LIMIT;
    if (!long && !node.querySelector(CONTROLS) && !node.shadowRoot) return;
    if (!long) controlsOnly += 1;
    childrenOf(node).forEach(walk);
    if (!long) controlsOnly -= 1;
    flush();
}

function frame(node) {
    flush();
    if (above(node)) return;
    let inside = null;
    try {
        inside = node.contentDocument;
    } catch {
        inside = null;
    }
    const name = quoted(node.title || node.name || '');
    if (!inside?.body) {
        push(`(frame ${name} of another site, not readable: ${plain(cut(node.src ?? '', NAME_LIMIT))})`);
        return;
    }
    push(`(frame ${name})`);
    walk(inside.body);
    flush();
    push('(end of frame)');
}

function text(node) {
    const parent = parentOf(node) ?? node.parentNode?.host;
    if (controlsOnly || !parent || !node.data.trim()) {
        if (!controlsOnly && node.data && !/\s$/.test(current)) add(' ');
        return;
    }
    const style = styleOf(parent);
    if (style.visibility !== 'visible' || above(parent)) return;
    if (style.whiteSpace.startsWith('pre')) {
        const [first, ...rest] = plain(node.data).split('\n');
        current += first;
        for (const line of rest) {
            if (current.trim()) push(current.trimEnd());
            current = line;
        }
        return;
    }
    add(plain(node.data).replace(/\s+/g, ' '));
}

function headingLevel(node) {
    const tag = /^h([1-6])$/.exec(node.localName);
    if (tag) return Number(tag[1]);
    return node.getAttribute('role') === 'heading' ? Math.min(6, Math.max(1, Number(node.getAttribute('aria-level')) || 2)) : 0;
}

function special(node) {
    switch (node.localName) {
        case 'br':
            flush();
            return true;
        case 'iframe':
        case 'frame':
            frame(node);
            return true;
        case 'img':
            if (!controlsOnly && node.alt && !above(node)) add(` (image ${quoted(node.alt)}) `);
            return true;
        case 'canvas':
        case 'video':
            if (!controlsOnly && !above(node)) {
                flush();
                push(`(${node.localName}, only a screenshot shows it)`);
            }
            return true;
        default:
            return false;
    }
}

function walk(node) {
    if (full) return;
    if (node.nodeType === Node.TEXT_NODE) return text(node);
    if (node.nodeType !== Node.ELEMENT_NODE || SKIPPED.has(node.localName)) return;
    const style = styleOf(node);
    if (style.display === 'none') return;
    if (special(node)) return;
    const role = style.visibility === 'visible' ? roleOf(node, style) : null;
    if (role) return control(node, role);
    const level = headingLevel(node);
    if (level) {
        flush();
        if (!controlsOnly && style.visibility === 'visible' && !above(node)) {
            const heading = textOf(node, VALUE_LIMIT);
            if (heading) push(`${'#'.repeat(level)} ${plain(cut(heading, VALUE_LIMIT))}`);
        }
        controlsOnly += 1;
        childrenOf(node).forEach(walk);
        controlsOnly -= 1;
        flush();
        return;
    }
    const cell = ['td', 'th'].includes(node.localName);
    const block = !cell && !/^(inline|contents|ruby)/.test(style.display);
    if (block) flush();
    if (node.localName === 'li' && !controlsOnly) current += '- ';
    if (cell && current.trim()) current = `${current.trimEnd()} | `;
    childrenOf(node).forEach(walk);
    if (current.trim() === '-') current = '';
    if (block) flush();
    else if (style.display !== 'inline') add(' ');
}

function listing(scrolled) {
    elements = new Map(start ? globalThis.agentElements : []);
    lines = [];
    current = '';
    size = 0;
    full = false;
    skipped = false;
    controlsOnly = 0;
    fromView = scrolled;
    walk(sought ?? document.body);
    flush();
    globalThis.agentElements = elements;
}

if (!document.body) return '-the page is empty; wait for it to load and read it again';
listing(false);
if (full && !start) listing(true);
if (find) {
    const wanted = find.toLowerCase();
    const hits = lines.flatMap((line, at) => (line.toLowerCase().includes(wanted) ? [at] : []));
    if (!hits.length) return '+(nothing on the page holds this text)';
    const shown = new Set(hits.slice(0, 100).flatMap((at) => [at - 1, at, at + 1]));
    const found = [...shown].filter((at) => lines[at] !== undefined).sort((a, b) => a - b);
    const text = found.map((at, n) => (n && found[n - 1] !== at - 1 ? `…\n${lines[at]}` : lines[at])).join('\n');
    return `+(${hits.length} of ${lines.length} lines)\n${cut(text, Number(room))}`;
}
const notes = [];
if (skipped) notes.push('(This starts where the page is scrolled to; scroll up to see what comes before.)');
const tail = full ? [`(The page goes on; this was cut. ${start ? 'Read an element inside it' : 'Scroll down and read again'} to see more.)`] : [];
return `+${[...notes, ...lines, ...tail].join('\n')}`;
