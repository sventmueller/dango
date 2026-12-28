const POINTER = { pointerId: 1, pointerType: 'mouse', isPrimary: true };
const pause = (time) => new Promise((done) => setTimeout(done, time));

// Synthetic events do not set `:hover`, so the page's rules for it are repeated for an attribute.
function showHover(chain) {
    const page = chain[0].ownerDocument;
    for (const old of page.querySelectorAll('[data-agent-hover]')) old.removeAttribute('data-agent-hover');
    for (const one of chain) one.setAttribute('data-agent-hover', '');
    const repeated = (rules) => [...rules].map((rule) => {
        if (!rule.cssText.includes(':hover')) return '';
        if (rule.selectorText) return rule.cssText.replaceAll(':hover', '[data-agent-hover]');
        const inside = rule.cssRules ? repeated(rule.cssRules) : '';
        return inside ? `${rule.cssText.slice(0, rule.cssText.indexOf('{'))}{${inside}}` : '';
    }).join('\n');
    const texts = [...page.styleSheets].map((sheet) => {
        try {
            return repeated(sheet.cssRules);
        } catch {
            return '';
        }
    });
    try {
        const sheet = new page.defaultView.CSSStyleSheet();
        sheet.replaceSync(texts.join('\n'));
        const old = globalThis.agentHoverSheet;
        page.adoptedStyleSheets = [...page.adoptedStyleSheets.filter((one) => one !== old), sheet];
        globalThis.agentHoverSheet = sheet;
    } catch {
        // The events count even where the look does not follow.
    }
}

function moveTo(target, at, keys = {}, buttons = 0) {
    const mouse = { ...keys, clientX: at.x, clientY: at.y, buttons };
    const pointer = { ...mouse, ...POINTER };
    const chain = [];
    for (let one = target; one; one = parentOf(one)) chain.push(one);
    const before = (globalThis.agentHover ?? []).filter((one) => one.isConnected);
    if (before[0] !== target) {
        if (before[0]) {
            fire(before[0], PointerEvent, 'pointerout', pointer);
            fire(before[0], MouseEvent, 'mouseout', mouse);
        }
        for (const left of before.filter((one) => !chain.includes(one))) {
            fire(left, PointerEvent, 'pointerleave', { ...pointer, bubbles: false });
            fire(left, MouseEvent, 'mouseleave', { ...mouse, bubbles: false });
        }
        fire(target, PointerEvent, 'pointerover', pointer);
        fire(target, MouseEvent, 'mouseover', mouse);
        for (const entered of chain.filter((one) => !before.includes(one)).reverse()) {
            fire(entered, PointerEvent, 'pointerenter', { ...pointer, bubbles: false });
            fire(entered, MouseEvent, 'mouseenter', { ...mouse, bubbles: false });
        }
    }
    fire(target, PointerEvent, 'pointermove', pointer);
    fire(target, MouseEvent, 'mousemove', mouse);
    globalThis.agentHover = chain;
}

function hover() {
    const at = reach(node);
    if (at.problem) return `${at.quotes ? '~' : '-'}element ${element} ${at.problem}`;
    moveTo(node, at);
    showHover(globalThis.agentHover);
    return '+';
}

// The element at a point of the view, inside the frames that can be read, with the point as its frame counts it.
function pointed(x, y) {
    let page = document;
    for (;;) {
        const hit = deepest(page, x, y);
        if (!hit) return null;
        const inside = ['iframe', 'frame'].includes(hit.localName) ? hit.contentDocument : null;
        if (!inside) return { target: hit, at: { x, y } };
        const place = hit.getBoundingClientRect();
        x -= place.left + hit.clientLeft;
        y -= place.top + hit.clientTop;
        page = inside;
    }
}

async function drag() {
    if (missing(other)) return missing(other);
    const onto = named(other);
    const from = reach(node);
    if (from.problem) return `${from.quotes ? '~' : '-'}element ${element} ${from.problem}`;
    moveTo(node, from);
    down(node, { clientX: from.x, clientY: from.y, button: 0, detail: 1 });
    const to = reach(onto);
    if (to.problem) return `${to.quotes ? '~' : '-'}element ${other} ${to.problem}`;
    const mouse = { clientX: to.x, clientY: to.y };
    const dragged = node.closest('[draggable=true]');
    if (dragged) {
        const dataTransfer = new DataTransfer();
        const start = { clientX: from.x, clientY: from.y, dataTransfer };
        if (fire(dragged, DragEvent, 'dragstart', start)) {
            await pause(20);
            fire(dragged, DragEvent, 'drag', start);
            fire(onto, DragEvent, 'dragenter', { ...mouse, dataTransfer });
            const takes = !fire(onto, DragEvent, 'dragover', { ...mouse, dataTransfer });
            await pause(20);
            if (takes) fire(onto, DragEvent, 'drop', { ...mouse, dataTransfer });
            else fire(onto, DragEvent, 'dragleave', { ...mouse, dataTransfer });
            fire(dragged, DragEvent, 'dragend', { ...mouse, dataTransfer });
            return takes ? '+' : `-element ${other} takes nothing dropped on it`;
        }
    }
    const steps = 8;
    for (let step = 1; step <= steps; step += 1) {
        const at = { x: from.x + ((to.x - from.x) * step) / steps, y: from.y + ((to.y - from.y) * step) / steps };
        const over = pointed(at.x, at.y);
        if (over) moveTo(over.target, over.at, {}, 1);
        await pause(16);
    }
    up(onto, { ...mouse, button: 0, detail: 1 });
    return '+';
}

function wheel(target, at) {
    const [deltaX, deltaY] = [Number(across), Number(along)];
    const options = { clientX: at.x, clientY: at.y, deltaX, deltaY };
    if (!fire(target, WheelEvent, 'wheel', options)) return;
    const view = target.ownerDocument.defaultView;
    for (let one = target; one; one = parentOf(one)) {
        const style = view.getComputedStyle(one);
        const scrolls = (axis, size, room) => /auto|scroll/.test(axis) && size > room;
        const tall = deltaY && scrolls(style.overflowY, one.scrollHeight, one.clientHeight);
        const wide = deltaX && scrolls(style.overflowX, one.scrollWidth, one.clientWidth);
        if (tall || wide) {
            one.scrollBy({ left: deltaX, top: deltaY, behavior: 'instant' });
            return;
        }
    }
    view.scrollBy({ left: deltaX, top: deltaY, behavior: 'instant' });
}

function mouse() {
    const hit = pointed(Number(x), Number(y));
    if (!hit) return `-${x},${y} is outside the visible part of the page`;
    const { target, at } = hit;
    const plain = { clientX: at.x, clientY: at.y, button: 0, detail: 1 };
    switch (options) {
        case 'click':
        case 'double':
            press(target, at, { double: options === 'double' });
            break;
        case 'down':
            moveTo(target, at);
            down(target, plain);
            globalThis.agentPressed = target;
            break;
        case 'up': {
            const pressed = globalThis.agentPressed;
            globalThis.agentPressed = null;
            up(target, plain);
            if (pressed === target && target.isConnected) target.click?.();
            break;
        }
        case 'wheel':
            wheel(target, at);
            break;
        default:
            moveTo(target, at, {}, globalThis.agentPressed ? 1 : 0);
            showHover(globalThis.agentHover);
    }
    return '+';
}
