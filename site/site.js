{
  const $ = (id) => document.getElementById(id);
  const EN = {
    navWhat: 'What it does', navHow: 'How it works', navInstall: 'Install', title: 'Volume and brightness under your finger',
    lead: 'Hold one key and slide a finger along the edge of the trackpad. What you need changes at once.',
    req: 'Free. macOS 11 or newer, Windows 10 and 11. For laptops with a trackpad.', try: 'Try it: slide on the coloured parts of the trackpad.',
    whatT: 'Four edges of the trackpad, four controls',
    volume: 'Volume', volumeP: 'Slide up or down on the right edge.', volumeW: 'Mac and Windows',
    brightness: 'Screen brightness', brightnessP: 'Slide up or down on the left edge.', brightnessW: 'Mac and Windows, the laptop\'s own screen',
    keyboard: 'Keyboard light', keyboardP: 'Slide left or right on the bottom edge.', keyboardW: 'MacBooks with a keyboard light, some ASUS and Lenovo laptops',
    tabs: 'Tabs', tabsP: 'Slide along the top and go through your open tabs.', tabsW: 'Mac and Windows',
    howT: 'Three moves, one hand', s1: 'Hold the key', s1p: '⌘ on Mac, Ctrl on Windows. Change it to any key you like, or to two keys.',
    s2: 'Slide a finger', s2p: 'A light touch is enough. The pointer stays where it is and the screen shows how much.',
    s3: 'Let go', s3p: 'The trackpad is a plain trackpad again. Shortcuts such as ⌘C keep working.',
    setT: 'You decide what goes where', f1: 'Zones', f1p: 'Drag, resize or switch off zones on a picture of your trackpad.',
    f2: 'Separate keys', f2p: 'One key for volume, another for brightness. Or one for everything.',
    f3: 'Touch or press', f3p: 'Whichever suits you. Sensitivity can be set too.',
    f4: 'Hint window', f4p: 'Shows on the screen what is where. Switch it off once you know.',
    f5: 'Updates itself', f5p: 'Small updates install by themselves. Before a large one Flitfy asks you.',
    f6: 'Private', priv: 'The keys you press are never recorded. The internet is used only to look for a new version, and that can be switched off.',
    supP: 'On Windows every maker does the keyboard light differently. The settings show whether it works on your laptop.',
    insT: 'Installed in a minute', m1: 'Open the downloaded file and drag Flitfy to Applications.',
    m2: 'Open Flitfy. If macOS stops it: System Settings, Privacy & Security, Open Anyway.', m3: 'Turn Flitfy on in the Accessibility list. Without it the keys cannot be seen.',
    w1: 'Open the downloaded file.', w2: 'If SmartScreen appears: More info, then Run anyway.', w3: 'Flitfy opens and stays among the icons next to the clock.',
    foot: 'For Mac and Windows trackpads', forMac: 'Download for Mac', forWin: 'Download for Windows', soon: 'Coming soon', other: "O'zbekcha",
    pages: ['Music', 'Photos', 'Weather', 'Notes'], song: 'Evening road', singer: 'Now playing', city: 'Samarkand, sunny', todo: ['Buy bread', 'Call mum', 'Finish the slides', 'Evening walk'],
  };
  const UZ = { forMac: 'Mac uchun yuklab olish', forWin: 'Windows uchun yuklab olish', soon: 'Tez orada', other: 'English',
    pages: ['Musiqa', 'Foto', 'Ob-havo', 'Eslatma'], song: "Oqshom yo'li", singer: 'Hozir chalinyapti', city: 'Samarqand, ochiq', todo: ['Non olish', "Onamga qo'ng'iroq", 'Taqdimotni tugatish', 'Kechqurun sayr'] };
  const texts = [...document.querySelectorAll('[data-t]')];
  for (const el of texts) UZ[el.dataset.t] = el.textContent;
  let lang = 'uz', files = [];
  try { lang = localStorage.getItem('lang') || lang; } catch {}
  const t = (k) => (lang === 'en' ? EN : UZ)[k];

  // ---- downloads: the build puts files.json beside the installers ----
  const onMac = /Mac/.test(navigator.userAgent);
  const GET = [['Flitfy-mac.dmg', 'forMac', 'macOS 11+', onMac], ['Flitfy-windows.exe', 'forWin', 'Windows 10, 11', !onMac]].sort((a, b) => b[3] - a[3]);
  function speak() {
    document.documentElement.lang = lang;
    for (const el of texts) el.textContent = t(el.dataset.t);
    $('lang').textContent = t('other');
    $('lang').lang = lang === 'en' ? 'uz' : 'en';
    const html = GET.map(([f, k, os, mine]) => (files.includes(f)
      ? `<a href="downloads/${f}" download class="${mine ? '' : 'other'}">${t(k)}<small>${os}</small></a>`
      : `<span>${k === 'forMac' ? 'Mac' : 'Windows'}<small>${t('soon')}</small></span>`)).join('');
    for (const g of document.querySelectorAll('.get')) g.innerHTML = html;
    openTab(tab);
    hud();
  }
  $('lang').addEventListener('click', () => {
    lang = lang === 'en' ? 'uz' : 'en';
    try { localStorage.setItem('lang', lang); } catch {}
    speak();
  });

  // ---- the laptop ----
  const zone = (action, x, y, w, h, axis) => ({ action, axis, enabled: true, rect: { x, y, w, h } });
  const ZONES = [zone('brightness', 0, 0, 0.22, 0.76, 'vertical'), zone('volume', 0.78, 0, 0.22, 0.76, 'vertical'), zone('keyboard', 0, 0.78, 1, 0.22, 'horizontal'), zone('tabs', 0.24, 0, 0.52, 0.22, 'horizontal')];
  const level = { brightness: 0.9, volume: 0.6, keyboard: 0.5 };
  let shown = ['volume'], drag = null, demo = false;
  for (const l of document.querySelectorAll('.logo')) l.innerHTML = LOGO;
  const key = (label, w = 1, name = '') => `<kbd style="--w:${w}" class="${name || (label.includes('\n') ? 'd' : label.length > 1 ? 's' : '')}">${label}</kbd>`;
  const row = (...k) => `<div aria-hidden="true">${k.map((x) => (Array.isArray(x) ? key(...x) : key(x))).join('')}</div>`;
  const FN = { 0: 'brightness', 1: 'brightness', 4: 'keyboard', 5: 'keyboard', 10: 'volume', 11: 'volume' };
  $('keys').innerHTML = [
    row(['esc', 1.5], ...Array.from({ length: 12 }, (_, i) => [FN[i] ? icon(FN[i]) : `F${i + 1}`, 1, 's']), ['', 1, 'id']),
    row('~\n`', ...[...'!@#$%^&*()_+'].map((c, i) => `${c === '&' ? '&amp;' : c}\n${'1234567890-='[i]}`), ['delete', 1.6]),
    row(['tab', 1.6], ...'QWERTYUIOP', '{\n[', '}\n]', '|\n\\'),
    row(['caps', 1.9], ...'ASDFGHJKL', ':\n;', '"\n\'', ['return', 1.9]),
    row(['shift', 2.45], ...'ZXCVBNM', '&lt;\n,', '&gt;\n.', '?\n/', ['shift', 2.45]).replaceAll('class="s" ', ''),
    row('fn', ['⌃'], ['⌥'], ['⌘', 1.3, 'hold'], [' ', 5.4], ['⌘', 1.3], ['⌥']).replace(/<\/div>$/, `<div class="arrows">${'▲◀▼▶'.replace(/./gu, (c) => `<kbd>${c}</kbd>`)}</div></div>`),
  ].join('');
  const clock = () => { $('clock').textContent = new Date().toTimeString().slice(0, 5); };
  clock();
  setInterval(clock, 20000);
  const BARS = [42, 70, 55, 88, 64, 95, 74, 50, 82, 60, 90, 48, 72, 36];
  const PAGES = [
    () => `<div><b>${t('song')}</b><small>${t('singer')}</small></div><div id="eq">${BARS.map((h) => `<i style="--h:${h}%"></i>`).join('')}</div>`,
    () => '<svg viewBox="0 0 100 60" preserveAspectRatio="xMidYMid slice"><path fill="#ffd3a1" d="M0 0h100v60H0z"/><circle cx="70" cy="21" r="8" fill="#fff4d6"/><path fill="#e98a7b" d="M0 36l20-18 16 14 18-20 24 24 22-12v36H0z"/><path fill="#a94468" d="M0 46l26-14 20 12 26-14 28 14v16H0z"/><path fill="#4d1a45" d="M0 54c30-10 62 4 100-6v12H0z"/></svg>',
    () => `<svg viewBox="0 0 100 60" preserveAspectRatio="xMidYMid slice"><path fill="#7db9ff" d="M0 0h100v60H0z"/><circle cx="76" cy="20" r="13" fill="#ffd34f"/><path fill="#fff" opacity=".9" d="M52 60a13 13 0 0 1 8-21 17 17 0 0 1 32-2 12 12 0 0 1 8 5v18z"/></svg><div><b>24°</b><small>${t('city')}</small></div>`,
    () => `<div><b>${t('pages')[3]}</b><ul>${t('todo').map((x) => `<li>${x}</li>`).join('')}</ul></div>`,
  ];
  const GROUND = ['var(--volume)', '#ffd3a1', '#7db9ff', '#fff3c4'];
  let tab = 0;
  function openTab(n) {
    tab = (n + PAGES.length) % PAGES.length;
    $('tabs').innerHTML = t('pages').map((l, i) => `<span class="${i === tab ? 'now' : ''}">${l}</span>`).join('');
    $('page').style.setProperty('--c', GROUND[tab]);
    $('page').innerHTML = PAGES[tab]();
  }
  const pad = drawPad($('pad'), ZONES);

  function hud() {
    const [a] = shown, tabs = a === 'tabs';
    $('hud').hidden = tabs;
    $('hud-t').textContent = tabs ? '' : t(a);
    $('hud-v').textContent = tabs ? '' : `${Math.round(level[a] * 100)}%`;
    $('hud').style.setProperty('--now', tabs ? 0 : level[a]);
  }
  function apply() {
    $('laptop').style.setProperty('--light', level.brightness);
    $('laptop').style.setProperty('--glow', level.keyboard);
    $('laptop').style.setProperty('--vol', level.volume);
    for (const a in level) pad.level(a, level[a]);
    hud();
  }
  const at = (e) => { const b = $('pad').getBoundingClientRect(); return { x: Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)), y: Math.min(1, Math.max(0, (e.clientY - b.top) / b.height)) }; };
  $('pad').addEventListener('pointerdown', (e) => {
    demo = false;
    const p = at(e);
    const z = ZONES.find(({ rect: r }) => p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h);
    pad.finger(p);
    if (!z) return;
    drag = { z, p, from: z.action === 'tabs' ? tab : level[z.action] };
    $('pad').setPointerCapture(e.pointerId);
    pad.active(z.action);
    shown = [z.action];
    hud();
  });
  $('pad').addEventListener('pointermove', (e) => {
    if (!drag) return;
    const p = at(e), { z } = drag;
    pad.finger(p);
    const d = z.axis === 'vertical' ? drag.p.y - p.y : p.x - drag.p.x;
    if (z.action === 'tabs') { const n = drag.from + Math.trunc(d / 0.09) + PAGES.length * 4; if (n % PAGES.length !== tab) openTab(n); return; }
    level[z.action] = Math.min(1, Math.max(0, drag.from + d * 1.35));
    apply();
  });
  const stop = () => { drag = null; pad.active(null); };
  $('pad').addEventListener('pointerup', stop);
  $('pad').addEventListener('pointercancel', stop);
  pad.active('volume');
  pad.finger({ x: 0.89, y: 0.34 });

  // ---- small trackpads: where each function is ----
  for (const [id, a, v, x, y] of [['m1', 'volume', 0.7, 0.89, 0.25], ['mini-volume', 'volume', 0.7, 0.89, 0.25], ['mini-brightness', 'brightness', 0.6, 0.11, 0.33], ['mini-keyboard', 'keyboard', 0.7, 0.7, 0.89], ['mini-tabs', 'tabs', 1, 0.6, 0.11]]) {
    const m = drawPad($(id), ZONES);
    m.active(a); m.level(a, v); m.finger({ x, y });
  }

  // ---- the laptop plays by itself until someone touches its trackpad ----
  // action, seconds, from, to; null is a pause
  const SHOW = [['volume', 1.6, 0.6, 0.95], [null, 0.5], ['volume', 1.8, 0.95, 0.4], [null, 0.8], ['brightness', 1.5, 0.9, 0.35], [null, 0.3], ['brightness', 1.5, 0.35, 0.95], [null, 0.8], ['keyboard', 1.5, 0.5, 0.05], [null, 0.3], ['keyboard', 1.6, 0.05, 1], [null, 0.8], ['tabs', 1.8, 0, 4], [null, 0.8], ['volume', 1.4, 0.4, 0.6], [null, 1]];
  const total = SHOW.reduce((n, x) => n + x[1], 0);
  let clockAt = 0, last = 0, visible = true, step = -1;
  function play(now) {
    if (!demo) return;
    requestAnimationFrame(play);
    const dt = Math.min(0.05, (now - last) / 1000);
    last = now;
    if (!visible) return;
    clockAt = (clockAt + dt) % total;
    let at = clockAt, i = 0;
    while (at > SHOW[i][1]) at -= SHOW[i++][1];
    const [a, time, from, to] = SHOW[i];
    if (i !== step) { step = i; pad.active(a); if (a) shown = [a]; else pad.finger(null); hud(); }
    if (!a) return;
    const k = at / time, v = from + (to - from) * k * k * (3 - 2 * k);
    if (a === 'tabs') { if (Math.floor(v) % PAGES.length !== tab) openTab(Math.floor(v)); pad.finger({ x: 0.3 + 0.1 * v, y: 0.11 }); return; }
    level[a] = v;
    pad.finger(a === 'keyboard' ? { x: 0.06 + 0.88 * v, y: 0.89 } : { x: a === 'volume' ? 0.89 : 0.11, y: 0.7 - 0.62 * v });
    apply();
  }
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
    demo = true;
    new IntersectionObserver(([e]) => { visible = e.isIntersecting; }).observe($('laptop'));
    setTimeout(() => { last = performance.now(); requestAnimationFrame(play); }, 900);
  }
  openTab(0);
  apply();
  speak();
  fetch('downloads/files.json').then((r) => (r.ok ? r.json() : [])).then((f) => { files = f; speak(); }).catch(() => {});
}
