const isOn = (of) => (of.localName === 'input' ? of.checked : of.getAttribute('aria-checked') === 'true');

function toggle(field, value, id) {
    if (!['true', 'false'].includes(value)) return `-element ${id} is a checkbox or radio button; give it true or false`;
    if (isOn(field) === (value === 'true')) return null;
    if (value === 'false' && (field.type === 'radio' || field.getAttribute('role') === 'radio')) return `-element ${id} is a radio button; choose another one of its group instead`;
    let [target, at] = [field, reach(field)];
    for (const label of at.problem ? field.labels ?? [] : []) {
        const place = reach(label);
        if (!place.problem) [target, at] = [label, place];
    }
    if (at.problem) return `${at.quotes ? '~' : '-'}element ${id} ${at.problem}`;
    press(target, at);
    return null;
}

function form() {
    const entries = JSON.parse(text);
    for (const [id] of entries) if (missing(id)) return `${missing(id)}; nothing was filled in`;
    let done = 0;
    for (const [id, value] of entries) {
        const after = (why) => (done ? `${why} (the ${done} before it are filled in)` : why);
        if (missing(id)) return after(missing(id));
        const one = named(id);
        if (isDisabled(one)) return after(`-element ${id} is disabled`);
        const role = one.getAttribute('role');
        const toggles = (one.localName === 'input' && ['checkbox', 'radio'].includes(one.type)) || ['checkbox', 'radio', 'switch'].includes(role);
        const fields = 'input:not([type=hidden]),textarea,select,[contenteditable]';
        const field = toggles || one.matches('input,textarea,select') || one.isContentEditable ? one : one.querySelector(fields);
        if (!field) return after(`-element ${id} is no field`);
        const why = toggles ? toggle(field, value.trim().toLowerCase(), id) : fill(field, value, id);
        if (why) return after(why);
        done += 1;
    }
    return '+';
}

// Has the page ask for files, which the browser answers with those of the agent.
function chooser() {
    if (isDisabled(node)) return `-element ${element} is disabled`;
    const input = node.matches('input[type=file]') ? node : node.control ?? node.querySelector('input[type=file]');
    if (input?.type === 'file') {
        input.click();
        return '+';
    }
    return click();
}
