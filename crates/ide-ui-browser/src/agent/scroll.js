const down = direction === 'down';
const page = document.scrollingElement;
const hasRoom = (node) => (down ? node.scrollHeight - node.clientHeight - node.scrollTop > 1 : node.scrollTop > 1);

function inside() {
    let node = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    for (; node && node !== page; node = node.parentElement ?? node.getRootNode().host) {
        if (/auto|scroll/.test(getComputedStyle(node).overflowY) && hasRoom(node)) return node;
    }
    return null;
}

const target = page && hasRoom(page) ? page : inside();
if (!target) return down ? '+The page is already at its end.' : '+The page is already at its top.';
target.scrollBy({ top: (down ? 0.85 : -0.85) * target.clientHeight, behavior: 'instant' });
const top = Math.round(target.scrollTop);
return `+Shows ${top} to ${top + target.clientHeight} of ${target.scrollHeight} pixels.`;
