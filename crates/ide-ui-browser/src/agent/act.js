const named = (id) => globalThis.agentElements?.get(id);

function missing(id) {
    const node = named(id);
    if (!node) return `-no element ${id}; read the page again`;
    return node.isConnected ? null : `-element ${id} is gone; read the page again`;
}

const node = element ? named(element) : null;
if (element && missing(element)) return missing(element);

const parentOf = (of) => of.parentElement ?? of.getRootNode().host ?? null;
const tagOf = (of) => `<${of.localName}${of.id ? ` id=${JSON.stringify(of.id.slice(0, 60))}` : ''}>`;

function holds(outer, inner) {
    for (let at = inner; at; at = parentOf(at)) if (at === outer) return true;
    return false;
}

function deepest(root, x, y) {
    let hit = root.elementFromPoint(x, y);
    while (hit?.shadowRoot) {
        const inner = hit.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === hit) break;
        hit = inner;
    }
    return hit;
}

// The first point of `target` a user could click, or why there is none.
function reach(target) {
    const style = target.ownerDocument.defaultView.getComputedStyle(target);
    if (style.visibility !== 'visible' || style.display === 'none') return { problem: 'is not visible' };
    target.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    const box = [...target.getClientRects()].find((rect) => rect.width > 0 && rect.height > 0);
    if (!box) return { problem: 'is not visible' };
    let covering = null;
    for (const [across, down] of [[0.5, 0.5], [0.2, 0.5], [0.8, 0.5], [0.5, 0.2], [0.5, 0.8]]) {
        const x = box.left + box.width * across;
        const y = box.top + box.height * down;
        const over = coverAt(target, x, y);
        if (!over) return { x, y };
        if (over !== target) covering = over;
    }
    if (!covering) return { problem: 'is out of view' };
    return { problem: `is covered by ${tagOf(covering)}; close or scroll away what covers it`, quotes: true };
}

// What lies over `target` at a point of its frame, `target` itself where the point is out of view.
function coverAt(target, x, y) {
    let inner = target;
    let [left, top] = [x, y];
    for (;;) {
        const hit = deepest(inner.ownerDocument, left, top);
        if (!hit) return target;
        const labelled = [...(inner.labels ?? [])].some((label) => holds(label, hit));
        if (!holds(inner, hit) && !labelled) return hit;
        const frame = inner.ownerDocument.defaultView.frameElement;
        if (!frame) return null;
        const place = frame.getBoundingClientRect();
        left += place.left + frame.clientLeft;
        top += place.top + frame.clientTop;
        inner = frame;
    }
}

function fire(target, Type, name, options) {
    const view = target.ownerDocument.defaultView;
    return target.dispatchEvent(new Type(name, { bubbles: true, cancelable: true, composed: true, view, ...options }));
}

// WebKit sends no focus events while its window has no keyboard focus, which this tab never takes.
function focusOn(target) {
    let heard = false;
    target.addEventListener('focus', () => (heard = true), { once: true, capture: true });
    target.focus?.({ preventScroll: true });
    if (heard || target.getRootNode().activeElement !== target) return;
    target.dispatchEvent(new FocusEvent('focus', { composed: true }));
    target.dispatchEvent(new FocusEvent('focusin', { bubbles: true, composed: true }));
}

const KEYS = { shift: 'shiftKey', control: 'ctrlKey', ctrl: 'ctrlKey', alt: 'altKey', option: 'altKey', meta: 'metaKey', command: 'metaKey', cmd: 'metaKey', controlormeta: 'metaKey' };

// The flags of the modifier keys `names`, or null where one is none.
function held(names) {
    const keys = {};
    for (const name of names) {
        const flag = KEYS[name.trim().toLowerCase()];
        if (!flag) return null;
        keys[flag] = true;
    }
    return keys;
}

function down(target, mouse) {
    const buttons = [1, 4, 2][mouse.button];
    fire(target, PointerEvent, 'pointerdown', { ...mouse, ...POINTER, buttons });
    if (!fire(target, MouseEvent, 'mousedown', { ...mouse, buttons })) return;
    const takes = 'a[href],button,input,select,textarea,summary,[tabindex],[contenteditable]';
    const focused = target.closest(takes);
    if (focused) focusOn(focused);
}

function up(target, mouse) {
    fire(target, PointerEvent, 'pointerup', { ...mouse, ...POINTER });
    fire(target, MouseEvent, 'mouseup', mouse);
}

function press(target, at, { button = 0, double = false, keys = {} } = {}) {
    moveTo(target, at, keys);
    for (let detail = 1; detail <= (double ? 2 : 1); detail += 1) {
        const mouse = { ...keys, clientX: at.x, clientY: at.y, button, detail };
        down(target, mouse);
        up(target, mouse);
        if (!target.isConnected) return;
        if (button === 2) fire(target, MouseEvent, 'contextmenu', mouse);
        else if (button === 1) fire(target, MouseEvent, 'auxclick', mouse);
        else fire(target, MouseEvent, 'click', mouse);
        if (!target.isConnected) return;
    }
    if (double) fire(target, MouseEvent, 'dblclick', { ...keys, clientX: at.x, clientY: at.y, button, detail: 2 });
}

const isDisabled = (of) => of.matches(':disabled') || Boolean(of.closest('[aria-disabled=true]'));

function click() {
    if (isDisabled(node)) return `-element ${element} is disabled`;
    if (node.localName === 'select' && !options.startsWith('right')) return `-element ${element} is a list of options; type the option's text into it instead`;
    if (node.localName === 'input' && node.type === 'file') return `-element ${element} takes files; use browser_upload for it`;
    let target = node;
    let at = reach(target);
    if (at.problem) {
        for (const label of node.labels ?? []) {
            const other = reach(label);
            if (!other.problem) [target, at] = [label, other];
        }
    }
    if (at.problem) return `${at.quotes ? '~' : '-'}element ${element} ${at.problem}`;
    const [button, double, ...names] = options.split(',').filter(Boolean);
    const keys = held(names);
    if (!keys) return '-modifiers are Shift, Control, Alt and Meta';
    press(target, at, { button: Math.max(0, ['left', 'middle', 'right'].indexOf(button)), double: double === 'double', keys });
    return '+';
}

function changed(field, data) {
    field.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data }));
    field.dispatchEvent(new Event('change', { bubbles: true }));
}

function choose(list, text, element) {
    if (list.multiple && text.includes('\n')) return chooseAll(list, text, element);
    const wanted = text.trim();
    const options = [...list.options].filter((option) => !option.disabled);
    const same = (told) => told.trim().toLowerCase() === wanted.toLowerCase();
    const option = options.find((one) => one.label.trim() === wanted || one.value === wanted)
        ?? options.find((one) => same(one.label) || same(one.value));
    if (!option) {
        const names = options.slice(0, 20).map((one) => JSON.stringify(one.label.trim().slice(0, 80))).join(', ');
        return `~element ${element} has no option ${JSON.stringify(wanted.slice(0, 80))}; it offers ${names}`;
    }
    focusOn(list);
    if (list.multiple) for (const one of list.options) one.selected = false;
    option.selected = true;
    changed(list, null);
    return null;
}

function chooseAll(list, text, element) {
    const wanted = text.split('\n').map((name) => name.trim()).filter(Boolean);
    const found = wanted.map((name) => [...list.options].find((one) => one.label.trim() === name || one.value === name));
    if (found.includes(undefined)) return `~element ${element} has no option ${JSON.stringify(wanted[found.indexOf(undefined)].slice(0, 80))}`;
    focusOn(list);
    for (const one of list.options) one.selected = found.includes(one);
    changed(list, null);
    return null;
}

function fill(field, text, element) {
    if (field.localName === 'select') return choose(field, text, element);
    if (field.isContentEditable) {
        focusOn(field);
        const inside = field.ownerDocument;
        inside.defaultView.getSelection().selectAllChildren(field);
        const done = text ? inside.execCommand('insertText', false, text) : inside.execCommand('delete');
        if (!done) {
            field.textContent = text;
            changed(field, text);
        }
        return null;
    }
    const plain = ['checkbox', 'radio', 'button', 'submit', 'reset', 'image', 'file', 'hidden'];
    if (field.localName === 'input' && plain.includes(field.type)) return `-element ${element} takes no text; click it instead`;
    if (field.readOnly) return `-element ${element} is read-only`;
    focusOn(field);
    // The setter of this script's own world, so a framework that replaced the page's sees the change by the event.
    field.value = text;
    changed(field, text);
    if (text && !field.value) return `-element ${element} did not take the text; a field of type ${field.type} wants its own format`;
    return null;
}

function enter(field) {
    const form = field.form;
    // WebKit submits the form by itself for some of these events.
    let sent = false;
    const events = ['submit', 'invalid', 'click'];
    const hear = () => (sent = true);
    for (const name of events) form?.addEventListener(name, hear, true);
    const key = { key: 'Enter', code: 'Enter', keyCode: 13, which: 13 };
    const pressed = fire(field, KeyboardEvent, 'keydown', key) && fire(field, KeyboardEvent, 'keypress', { ...key, charCode: 13 });
    if (field.isConnected) fire(field, KeyboardEvent, 'keyup', key);
    for (const name of events) form?.removeEventListener(name, hear, true);
    if (sent || !pressed || !form?.isConnected) return null;
    const button = [...form.elements].find((one) => ['submit', 'image'].includes(one.type));
    if (button?.disabled) return `-the text is in, but the form's button is disabled`;
    if (button) button.click();
    else form.requestSubmit();
    return null;
}

function type() {
    const fields = 'input:not([type=hidden]),textarea,select,[contenteditable]';
    const field = node.matches('input,textarea,select') || node.isContentEditable ? node : node.querySelector(fields);
    if (!field) return `-element ${element} is no field; click it instead`;
    if (isDisabled(field)) return `-element ${element} is disabled`;
    field.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
    return fill(field, text, element) ?? (submit === 'yes' ? enter(field) : null) ?? '+';
}
