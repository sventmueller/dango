globalThis.agentHighlight?.remove();
globalThis.agentHighlight = null;
if (!element) return '+';
const node = globalThis.agentElements?.get(element);
if (!node?.isConnected) return `-no element ${element}; read the page again`;
node.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
const page = node.ownerDocument;
const box = node.getBoundingClientRect();
const frame = page.createElement('div');
frame.style.cssText = 'all: initial; position: absolute; pointer-events: none; z-index: 2147483647; box-sizing: border-box; '
    + 'border: 3px solid #0a84ff; border-radius: 6px; box-shadow: 0 0 0 3px rgb(10 132 255 / 30%);'
    + `left: ${box.left + page.defaultView.scrollX - 5}px; top: ${box.top + page.defaultView.scrollY - 5}px; `
    + `width: ${box.width + 10}px; height: ${box.height + 10}px;`;
if (text) {
    const label = page.createElement('div');
    label.style.cssText = 'all: initial; position: absolute; left: -3px; top: 100%; margin-top: 6px; padding: 4px 8px; '
        + 'max-width: 320px; width: max-content; border-radius: 6px; background: #0a84ff; color: white; font: 13px -apple-system, sans-serif;';
    label.textContent = text.slice(0, 200);
    frame.append(label);
}
page.documentElement.append(frame);
globalThis.agentHighlight = frame;
return '+';
