if (!element) {
    const page = document.documentElement;
    return `+0 0 ${innerWidth} ${Math.max(page.scrollHeight, document.body?.scrollHeight ?? 0)}`;
}
const node = globalThis.agentElements?.get(element);
if (!node?.isConnected) return `-no element ${element}; read the page again`;
node.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
await new Promise((done) => setTimeout(done, 100));
const box = node.getBoundingClientRect();
let [left, top] = [box.left, box.top];
for (let view = node.ownerDocument.defaultView; view.frameElement; view = view.frameElement.ownerDocument.defaultView) {
    const place = view.frameElement.getBoundingClientRect();
    left += place.left + view.frameElement.clientLeft;
    top += place.top + view.frameElement.clientTop;
}
const [right, bottom] = [Math.min(left + box.width, innerWidth), Math.min(top + box.height, innerHeight)];
[left, top] = [Math.max(left, 0), Math.max(top, 0)];
if (right - left < 1 || bottom - top < 1) return `-element ${element} is not visible`;
return `+${left} ${top} ${right - left} ${bottom - top}`;
