{
  const $ = (id) => document.getElementById(id);
  const EN = {
    navHow: 'How it works', navInstall: 'Install', title: 'Volume and brightness under your finger',
    lead: 'Hold a key and slide a finger along the edge of the trackpad. Volume, screen brightness and keyboard light change at once.',
    req: 'macOS 11 or newer. Windows 10 and 11. For laptops with a trackpad.', try: 'Try it: press and slide on the coloured parts of the trackpad.',
    howT: 'Three moves, one hand', s1: 'Hold the key', s1p: '⌘ on Mac, Ctrl on Windows. Change it to any key you like, or to two keys.',
    s2: 'Slide a finger', s2p: 'No need to press the trackpad, a light touch is enough. The pointer stays where it is.',
    s3: 'Let go', s3p: 'The trackpad is a plain trackpad again. Shortcuts such as ⌘C keep working.',
    setT: 'You decide what goes where', f1: 'Zones', f1p: 'Drag, resize or switch off zones on a picture of your trackpad.',
    f2: 'Separate keys', f2p: 'One key for volume, another for brightness. Or one for everything.',
    f3: 'Light touch or press', f3p: 'Whichever suits you. Sensitivity can be set too.',
    f4: 'Hint window', f4p: 'While the key is held, a corner of the screen shows what is where. Switch it off once you know.',
    supT: 'What works where', volume: 'Volume', brightness: 'Screen brightness', keyboard: 'Keyboard light', track: 'Change song',
    yes: 'Yes', builtin: 'Built-in screen', macKeys: 'MacBooks with a keyboard light', winKeys: 'Some ASUS and Lenovo laptops',
    supP: 'Windows has no common way to set the keyboard light: every maker does it differently. The settings show whether it works on your laptop. On a computer without a trackpad the app opens, but waits until one is connected.',
    insT: 'Installed in a minute', m1: 'Open the downloaded file and drag Flitfy to Applications.',
    m2: 'Open Flitfy. If macOS stops it: System Settings, Privacy & Security, Open Anyway.', m3: 'Turn Flitfy on in the Accessibility list. Without it the keys cannot be seen.',
    w1: 'Open the downloaded file.', w2: 'If SmartScreen appears: More info, then Run anyway.', w3: 'Flitfy opens and stays among the icons next to the clock.',
    priv: 'Flitfy does not connect to the internet and never records the keys you press. Settings stay on your computer.',
    foot: 'For Mac and Windows trackpads', next: 'Next song', previous: 'Previous song', forMac: 'Download for Mac', forWin: 'Download for Windows', soon: 'Coming soon', other: "O'zbekcha",
  };
  const UZ = { next: "Keyingi qo'shiq", previous: "Oldingi qo'shiq", forMac: 'Mac uchun yuklab olish', forWin: 'Windows uchun yuklab olish', soon: 'Tez orada', other: 'English' };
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
    hud();
  }
  $('lang').addEventListener('click', () => {
    lang = lang === 'en' ? 'uz' : 'en';
    try { localStorage.setItem('lang', lang); } catch {}
    speak();
  });

  // ---- the laptop ----
  const zone = (action, x, y, w, h, axis) => ({ action, axis, enabled: true, rect: { x, y, w, h } });
  const ZONES = [zone('brightness', 0, 0, 0.22, 0.76, 'vertical'), zone('volume', 0.78, 0, 0.22, 0.76, 'vertical'), zone('keyboard', 0, 0.78, 1, 0.22, 'horizontal'), zone('track', 0.24, 0, 0.52, 0.22, 'horizontal')];
  const level = { brightness: 0.75, volume: 0.6, keyboard: 0.5 };
  let shown = ['volume'], drag = null;
  for (const l of document.querySelectorAll('.logo')) l.innerHTML = LOGO;
  $('keys').innerHTML = Array.from({ length: 42 }, () => '<i></i>').join('') + '<i></i><i></i><i></i><i class="hold"></i><i class="sp"></i>' + '<i></i>'.repeat(5);
  const pad = drawPad($('pad'), ZONES);

  function hud() {
    const [a, next] = shown;
    $('hud-t').textContent = a === 'track' ? t(next ? 'next' : 'previous') : t(a);
    $('hud-v').textContent = a === 'track' ? '' : `${Math.round(level[a] * 100)}%`;
  }
  function apply() {
    $('laptop').style.setProperty('--light', level.brightness);
    $('laptop').style.setProperty('--glow', level.keyboard);
    for (const a in level) pad.level(a, level[a]);
    hud();
  }
  const at = (e) => { const b = $('pad').getBoundingClientRect(); return { x: Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)), y: Math.min(1, Math.max(0, (e.clientY - b.top) / b.height)) }; };
  $('pad').addEventListener('pointerdown', (e) => {
    const p = at(e);
    const z = ZONES.find(({ rect: r }) => p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h);
    pad.finger(p);
    if (!z) return;
    drag = { z, p, from: level[z.action] };
    $('pad').setPointerCapture(e.pointerId);
    pad.active(z.action);
    if (z.action !== 'track') { shown = [z.action]; hud(); }
  });
  $('pad').addEventListener('pointermove', (e) => {
    if (!drag) return;
    const p = at(e), { z } = drag;
    pad.finger(p);
    const d = z.axis === 'vertical' ? drag.p.y - p.y : p.x - drag.p.x;
    if (z.action === 'track') { if (Math.abs(d) > 0.12) { shown = ['track', d > 0]; hud(); } return; }
    level[z.action] = Math.min(1, Math.max(0, drag.from + d * 1.35));
    apply();
  });
  const stop = () => { drag = null; pad.active(null); };
  $('pad').addEventListener('pointerup', stop);
  $('pad').addEventListener('pointercancel', stop);
  pad.active('volume');
  pad.finger({ x: 0.89, y: 0.34 });

  for (const [id, a, v, f] of [['m1', 'volume', 0.7, { x: 0.89, y: 0.25 }], ['m2', 'brightness', 0.4, null]]) {
    const m = drawPad($(id), ZONES);
    if (f) { m.active(a); m.level(a, v); m.finger(f); } else m.ready([]);
  }
  apply();
  speak();
  fetch('downloads/files.json').then((r) => (r.ok ? r.json() : [])).then((f) => { files = f; speak(); }).catch(() => {});
}
