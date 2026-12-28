const told = [];
for (const entry of performance.getEntriesByType('resource')) {
    if (['fetch', 'xmlhttprequest'].includes(entry.initiatorType)) continue;
    const status = entry.responseStatus ? ` ${entry.responseStatus}` : '';
    const size = entry.transferSize ? `, ${entry.transferSize} bytes` : '';
    told.push(`${entry.initiatorType}${status} ${entry.name.slice(0, 500)} (${Math.round(entry.duration)} ms${size})`);
}
return `+${told.slice(-200).join('\n')}`;
