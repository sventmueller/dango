const LIMIT = 30000;
let store;
try {
    store = kind === 'session' ? sessionStorage : localStorage;
} catch {
    return '-this page has no storage';
}
switch (action) {
    case 'set':
        try {
            store.setItem(name, value);
        } catch {
            return '-the storage of this site is full';
        }
        return '+Set.';
    case 'delete':
        if (store.getItem(name) === null) return '-there is no entry of this name';
        store.removeItem(name);
        return '+Deleted.';
    case 'clear':
        store.clear();
        return '+Cleared.';
    default: {
        const names = name ? [name] : Object.keys(store);
        const lines = names.filter((one) => store.getItem(one) !== null).map((one) => `${one} = ${store.getItem(one)}`);
        const all = lines.join('\n');
        return `+${all.length > LIMIT ? `${all.slice(0, LIMIT)}… (cut)` : all || '(empty)'}`;
    }
}
