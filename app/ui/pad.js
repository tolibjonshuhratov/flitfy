// Shared by the settings window, the hint and the website demo.
const ICONS = {
  brightness: '<circle cx="12" cy="12" r="4.2"/><path d="M12 2.8v2M12 19.2v2M2.8 12h2M19.2 12h2M5.5 5.5l1.4 1.4M17.1 17.1l1.4 1.4M5.5 18.5l1.4-1.4M17.1 6.9l1.4-1.4"/>',
  volume: '<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z"/><path d="M15.5 9.2a4 4 0 0 1 0 5.6M18.2 6.5a7.8 7.8 0 0 1 0 11"/>',
  keyboard: '<rect x="2.8" y="9" width="18.4" height="11" rx="2.4"/><path d="M8.5 16.5h7M6.8 12.8h.01M10.3 12.8h.01M13.8 12.8h.01M17.2 12.8h.01M12 3v2.4M6.8 4.2l1 1.8M17.2 4.2l-1 1.8"/>',
  tabs: '<path d="M3 18.5v-9a2 2 0 0 1 2-2h4.2l2 3H19a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12.5 7.5h3l1.6 3M8 4.2h9.5"/>',
};
const LOGO = '<svg viewBox="190 196 340 354" aria-hidden="true"><path fill="none" stroke="currentColor" stroke-width="29" stroke-linejoin="round" d="M370.5 223C449 223 501.4 245.4 502.8 285.4C503.4 341.9 430.6 355.3 362 355.9C312.6 356.2 285.5 348.6 284 334.9C281 313.6 320.3 307.4 356.3 306.9C420.6 307.9 468.2 333.9 467 371.6C467 416 422.1 438.9 349.6 440C307.2 441.6 271 429.2 270.2 404.5C270.2 397.3 275.3 387.9 289.3 386.7C320.3 386.3 336.1 418.4 335.5 456.8C334.8 495.9 317.7 521.5 285.7 522.4C226.7 526 217.5 449.7 216.3 373.8C213.1 271.1 267.5 221.9 370.5 223Z"/></svg>';
const icon = (a) => `<svg class="ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[a]}</svg>`;

/** Fills `el` with the zones of `config`; returns functions that show what is happening. */
function drawPad(el, zones) {
  el.innerHTML = zones
    .map((z, i) => {
      const r = z.rect, p = (v) => `${v * 100}%`;
      return `<div class="zone ${z.action} ${z.axis}" data-i="${i}" style="left:${p(r.x)};top:${p(r.y)};width:${p(r.w)};height:${p(r.h)}" ${z.enabled ? '' : 'hidden'}><i class="fill"></i>${icon(z.action)}</div>`;
    })
    .join('') + '<b class="finger" hidden></b>';
  const finger = el.querySelector('.finger');
  const zone = (a) => el.querySelector(`.zone.${a}`);
  return {
    zone,
    finger(c) {
      finger.hidden = !c;
      if (c) finger.style.cssText = `left:${c.x * 100}%;top:${c.y * 100}%`;
    },
    active(a) {
      for (const z of el.querySelectorAll('.zone')) z.classList.toggle('on', z.classList.contains(a));
    },
    level(a, v) {
      zone(a)?.style.setProperty('--level', v ?? 0);
    },
    ready(list) {
      for (const z of el.querySelectorAll('.zone')) z.classList.toggle('off', !!list && !list.some((a) => z.classList.contains(a)));
    },
  };
}
