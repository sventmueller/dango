const CODES = {
    Enter: 13, Tab: 9, Escape: 27, Backspace: 8, Delete: 46, ' ': 32, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40,
    Home: 36, End: 35, PageUp: 33, PageDown: 34,
};
const NAMES = { space: ' ', esc: 'Escape', return: 'Enter', left: 'ArrowLeft', right: 'ArrowRight', up: 'ArrowUp', down: 'ArrowDown', del: 'Delete' };

// The key and the modifiers of a chord such as `Meta+Shift+K`, whose last part may be `+` itself.
function chord() {
    const parts = text === '+' || text.endsWith('++') ? [...text.slice(0, -1).split('+').filter(Boolean), '+'] : text.split('+');
    const given = text === ' ' ? ' ' : parts.pop().trim();
    const known = [...Object.keys(CODES), ...Array.from({ length: 12 }, (_, at) => `F${at + 1}`)];
    const key = NAMES[given.toLowerCase()] ?? known.find((name) => name.toLowerCase() === given.toLowerCase()) ?? given;
    const keys = held(parts);
    const isKey = known.includes(key) || [...key].length === 1;
    return keys && isKey ? { key: keys.shiftKey && key.length === 1 ? key.toUpperCase() : key, keys } : null;
}

function focused() {
    let page = document;
    for (;;) {
        let at = page.activeElement;
        while (at?.shadowRoot?.activeElement) at = at.shadowRoot.activeElement;
        const inside = ['iframe', 'frame'].includes(at?.localName) ? at.contentDocument : null;
        if (!inside) return at ?? page.body;
        page = inside;
    }
}

const plainInputs = ['checkbox', 'radio', 'button', 'submit', 'reset', 'image', 'file', 'range', 'color'];
const takesText = (of) => of.isContentEditable || of.localName === 'textarea' || (of.localName === 'input' && !plainInputs.includes(of.type));

function moveFocus(from, back) {
    const reachable = 'a[href],button,input:not([type=hidden]),select,textarea,summary,iframe,[tabindex],[contenteditable]';
    const all = [...from.ownerDocument.querySelectorAll(reachable)]
        .filter((one) => one.tabIndex >= 0 && !isDisabled(one) && one.getClientRects().length)
        .map((one, at) => ({ one, at, order: one.tabIndex || Infinity }))
        .sort((a, b) => (a.order === b.order ? a.at - b.at : a.order - b.order))
        .map(({ one }) => one);
    if (!all.length) return;
    const now = all.indexOf(from);
    const next = all[now < 0 ? (back ? all.length - 1 : 0) : (now + (back ? -1 : 1) + all.length) % all.length];
    from.blur?.();
    focusOn(next);
    next.select?.();
    next.scrollIntoView({ block: 'nearest', behavior: 'instant' });
}

function scrollBy(target, key) {
    const page = target.ownerDocument.scrollingElement;
    if (!page) return;
    const most = page.clientHeight * 0.85;
    const ways = { ArrowUp: -40, ArrowDown: 40, PageUp: -most, PageDown: most, ' ': most, Home: -page.scrollHeight, End: page.scrollHeight };
    page.scrollBy({ top: ways[key] ?? 0, behavior: 'instant' });
}

function step(target, key, keys) {
    const forward = ['ArrowRight', 'ArrowDown'].includes(key);
    if (target.localName === 'select' && !target.multiple) {
        const at = target.selectedIndex + (forward ? 1 : -1);
        if (target.options[at]) {
            target.selectedIndex = at;
            changed(target, null);
        }
        return;
    }
    if (target.localName === 'input' && (target.type === 'range' || (target.type === 'number' && /Up|Down/.test(key)))) {
        if (['ArrowRight', 'ArrowUp'].includes(key)) target.stepUp();
        else target.stepDown();
        changed(target, null);
        return;
    }
    if (target.localName === 'input' && target.type === 'radio') {
        const group = [...target.getRootNode().querySelectorAll('input[type=radio]')].filter((one) => one.name === target.name && one.form === target.form);
        const next = group[(group.indexOf(target) + (forward ? 1 : -1) + group.length) % group.length];
        focusOn(next);
        next.click();
        return;
    }
    if (!takesText(target)) return scrollBy(target, key);
    const unit = /Up|Down/.test(key) ? 'line' : keys.altKey ? 'word' : keys.metaKey ? 'lineboundary' : 'character';
    target.ownerDocument.defaultView.getSelection().modify(keys.shiftKey ? 'extend' : 'move', forward ? 'forward' : 'backward', unit);
}

// What a browser does by itself for a key a user presses, which it leaves out for one a script makes up.
function follow(target, key, keys) {
    const page = target.ownerDocument;
    const commanded = keys.metaKey || keys.ctrlKey;
    if (commanded && key.toLowerCase() === 'a') {
        if (takesText(target) && target.select) target.select();
        else page.defaultView.getSelection().selectAllChildren(takesText(target) ? target : page.body);
        return null;
    }
    if (commanded && key.toLowerCase() === 'z') {
        page.execCommand(keys.shiftKey ? 'redo' : 'undo');
        return null;
    }
    if (key.startsWith('Arrow')) return step(target, key, keys) ?? null;
    if (commanded || keys.altKey) return null;
    switch (key) {
        case 'Tab':
            moveFocus(target, keys.shiftKey);
            return null;
        case 'Escape': {
            const open = [...page.querySelectorAll('dialog[open]')].pop();
            if (open && fire(open, Event, 'cancel', { bubbles: false })) open.close();
            for (const shown of page.querySelectorAll('[popover]:popover-open')) shown.hidePopover();
            return null;
        }
        case 'Backspace':
        case 'Delete':
            if (takesText(target)) page.execCommand(key === 'Delete' ? 'forwardDelete' : 'delete');
            return null;
        case 'Enter':
            if (target.isContentEditable || target.localName === 'textarea') page.execCommand('insertText', false, '\n');
            else if (target.matches('a[href],button,summary,[type=submit],[type=button],[type=reset]')) target.click();
            return null;
        case 'Home':
        case 'End':
            if (!takesText(target)) scrollBy(target, key);
            else page.defaultView.getSelection().modify(keys.shiftKey ? 'extend' : 'move', key === 'End' ? 'forward' : 'backward', 'lineboundary');
            return null;
        case 'PageUp':
        case 'PageDown':
            scrollBy(target, key);
            return null;
        default:
            break;
    }
    if ([...key].length !== 1) return null;
    if (takesText(target)) {
        if (!target.readOnly) page.execCommand('insertText', false, key);
    } else if (key === ' ') {
        if (target.matches('button,summary,input')) target.click();
        else scrollBy(target, key);
    }
    return null;
}

function key() {
    const asked = chord();
    if (!asked) return `~there is no key ${JSON.stringify(text.slice(0, 40))}; name one such as Enter, ArrowDown, a or Meta+Shift+K`;
    if (node) {
        if (isDisabled(node)) return `-element ${element} is disabled`;
        focusOn(node);
    }
    const target = node ?? focused();
    const { key, keys } = asked;
    const single = target.localName === 'input' && takesText(target);
    if (key === 'Enter' && single && !Object.keys(keys).length) return enter(target) ?? '+';
    const letter = /^[a-z]$/i.test(key);
    const keyCode = CODES[key] ?? (key.length === 1 ? key.toUpperCase().charCodeAt(0) : 0);
    const code = letter ? `Key${key.toUpperCase()}` : /^\d$/.test(key) ? `Digit${key}` : key === ' ' ? 'Space' : key;
    const event = { ...keys, key, code, keyCode, which: keyCode };
    const goes = fire(target, KeyboardEvent, 'keydown', event)
        && (key.length > 1 || keys.metaKey || keys.ctrlKey || fire(target, KeyboardEvent, 'keypress', { ...event, charCode: key.charCodeAt(0) }));
    if (goes && target.isConnected) follow(target, key, keys);
    const last = target.isConnected ? target : document.body;
    if (last) fire(last, KeyboardEvent, 'keyup', event);
    return '+';
}
