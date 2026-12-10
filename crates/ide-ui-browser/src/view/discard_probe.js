// Whether the page may be discarded: where it plays media or holds form input the user changed, null; else where it
// is scrolled to, which the tab returns to once it loads the page again.
const playing = [...document.querySelectorAll('video, audio')].some((media) => !media.paused && !media.ended);
const skipped = ['hidden', 'submit', 'button', 'reset', 'image'];
const edited = [...document.querySelectorAll('input, textarea, select')].some((field) => {
  if (field.type === 'checkbox' || field.type === 'radio') {
    return field.checked !== field.defaultChecked;
  }
  if (field.tagName === 'SELECT') {
    return [...field.options].some((option) => option.selected !== option.defaultSelected);
  }
  if (field.type === 'file') {
    return field.files.length > 0;
  }
  return !skipped.includes(field.type) && field.value !== field.defaultValue;
});
if (playing || edited) {
  return null;
}
return [window.scrollX, window.scrollY];
