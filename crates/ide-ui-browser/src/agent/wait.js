function shownText(root) {
    const own = root.innerText ?? '';
    const hosts = [...root.querySelectorAll('*')].filter((one) => one.shadowRoot);
    const inside = hosts.flatMap((host) => [...host.shadowRoot.children].map((child) => (child.localName === 'style' ? '' : shownText(child))));
    return [own, ...inside].join('\n');
}

const squeezed = (told) => told.replace(/\s+/g, ' ').trim();
const shown = squeezed(document.body ? shownText(document.body) : '');
const holds = (!text || shown.includes(squeezed(text))) && (!gone || !shown.includes(squeezed(gone)));
return holds ? '+yes' : '+no';
