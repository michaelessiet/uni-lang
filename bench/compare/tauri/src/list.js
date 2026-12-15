// A virtualized list of 10,000 rows in plain DOM: only the rows in view (plus a few) exist,
// and they are reused as the list scrolls.
const COUNT = 10000, ROW = 52, OVERSCAN = 4;
const viewport = document.getElementById('viewport');
const spacer = document.getElementById('spacer');
spacer.style.height = COUNT * ROW + 'px';
const pool = [];

function rowAt(k) {
  if (!pool[k]) {
    const el = document.createElement('div');
    el.className = 'row';
    el.innerHTML = '<div class="title"></div><div class="sub"></div>';
    spacer.appendChild(el);
    pool[k] = { el, title: el.firstChild, sub: el.lastChild, index: -1 };
  }
  return pool[k];
}

function render() {
  const first = Math.max(0, Math.floor(viewport.scrollTop / ROW) - OVERSCAN);
  const last = Math.min(COUNT, Math.ceil((viewport.scrollTop + viewport.clientHeight) / ROW) + OVERSCAN);
  let k = 0;
  for (let i = first; i < last; i++, k++) {
    const r = rowAt(k);
    if (r.index !== i) {
      r.index = i;
      r.el.style.top = i * ROW + 'px';
      r.title.textContent = 'Row ' + i;
      r.sub.textContent = 'Item number ' + i + ' of ' + COUNT;
    }
    r.el.hidden = false;
  }
  for (; k < pool.length; k++) pool[k].el.hidden = true;
}

viewport.addEventListener('scroll', render, { passive: true });
window.addEventListener('resize', render);
render();

// Report the first frame with the list in it: after load, the frame after next is presented.
window.addEventListener('load', () => {
  requestAnimationFrame(() => requestAnimationFrame(() => window.bench.firstFrame()));
});
