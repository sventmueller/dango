const element = globalThis.agentElements?.get(agentElement);
if (agentElement && !element?.isConnected) return `-no element ${agentElement}; read the page again`;

const pack = (value) => {
    if (value === undefined) return '+undefined';
    let told;
    try {
        told = value instanceof Element ? value.outerHTML : JSON.stringify(value, null, 1) ?? String(value);
    } catch {
        told = String(value);
    }
    return `+${told.length > 20000 ? `${told.slice(0, 20000)}… (cut, ${told.length} characters)` : told}`;
};
try {
    let value = /*SCRIPT*/;
    if (typeof value === 'function') value = value(element);
    return pack(await value);
} catch (error) {
    return `~the script failed: ${String(error?.stack ? `${error.name}: ${error.message}` : error).slice(0, 2000)}`;
}
