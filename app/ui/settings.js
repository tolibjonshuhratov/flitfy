{
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const ORDER = ['brightness', 'volume', 'keyboard', 'tabs'];
  const MIN = 0.12, SNAP = 0.02;
  const SITE = 'tolibjonshuhratov.github.io/flitfy';
  let config, status, os, version, t, pad;
  let update = null, updating = null; // the waiting version; 'busy' or 'failed'
  let tab = 'zones', picked = 'volume';
  let recording = null; // 'main' or a function's name
  let held = null, badKeys = false, askReset = false, saveTimer, dragging = false;

  const zoneOf = (a) => config.zones.find((z) => z.action === a);

  // ---- saving ----
  // A drag or a slider makes many changes; only the last one is written.
  function save(now) {
    clearTimeout(saveTimer);
    const send = () => { saveTimer = null; invoke('set_config', { config }).catch((e) => notice(t.failed + e)); };
    if (now) send(); else saveTimer = setTimeout(send, 200);
  }
  function change(f) { f(); render(); save(true); }

  // ---- keys ----
  const SYMBOL = {
    macos: { cmd: '⌘', ctrl: '⌃', alt: '⌥', shift: '⇧', fn: 'fn' },
    other: { cmd: 'Win', ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift', fn: 'Fn' },
  };
  const KEY = { Space: 'Space', Backquote: '`', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/', ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓' };
  const keys = (s) => [...s.mods.map((m) => (SYMBOL[os] || SYMBOL.other)[m]), ...(s.key ? [KEY[s.key] || s.key.replace(/^(Key|Digit)/, '')] : [])].map((k) => `<kbd>${k}</kbd>`).join('');

  function keyRow(who, shortcut) {
    if (recording !== who) return `<div class="keys">${keys(shortcut)}<button id="rec-${who}" data-rec="${who}">${t.change}</button></div>${badKeys === who ? `<p class="note">${t.badKeys}</p>` : ''}`;
    return `<div class="keys">${held ? keys(held) : `<span>${t.press}</span>`}<button id="rec-cancel" data-rec="">${t.cancel}</button></div><p class="note">${t.keysHelp}</p>`;
  }
  function record(who) {
    recording = who || null;
    held = null;
    badKeys = false;
    invoke('record', { on: !!who });
    render();
  }

  // ---- panels ----
  const check = (id, label, on) => `<label class="row"><span>${label}</span><input type="checkbox" id="${id}" ${on ? 'checked' : ''}></label>`;
  const seg = (name, now, options) => `<div class="seg">${options.map(([v, l]) => `<button id="${name}-${v}" data-set="${name}" data-v="${v}" aria-pressed="${v === now}">${l}</button>`).join('')}</div>`;

  function zonesPanel() {
    const z = zoneOf(picked);
    return ORDER.map((a) => {
      const it = zoneOf(a);
      const head = `<div class="row"><button class="fn ${a}" id="fn-${a}" data-pick="${a}" aria-pressed="${a === picked}"><i>${icon(a)}</i>${t[a]}</button><input type="checkbox" id="on-${a}" aria-label="${t[a]}" ${it.enabled ? 'checked' : ''}></div>`;
      if (a !== picked || !it.enabled) return head;
      const no = status.supported && status.supported[a] === false ? `<p class="note">${t.unsupported[a]}</p>` : '';
      const help = a === 'tabs' ? `<p class="note">${t.tabsHelp}</p>` : '';
      return `<div class="edit">${head}${no}${help}
        <div class="block"><b>${t.direction}</b>${seg('axis', z.axis, [['vertical', t.vertical], ['horizontal', t.horizontal]])}</div>
        ${check('invert', t.invert, z.invert)}
        ${check('own', t.own, !!z.shortcut)}
        ${z.shortcut ? keyRow(a, z.shortcut) + '<div style="height:10px"></div>' : ''}
      </div>`;
    }).join('');
  }

  const speed = () => `${Math.round(config.sensitivity * 100)}%`;
  function generalPanel() {
    const o = config.overlay;
    const places = ['t', 'c', 'b'].flatMap((r) => ['l', 'c', 'r'].map((c) => r + c));
    return `<div class="block" style="border:0;padding-top:0"><b>${t.shortcut}</b>${keyRow('main', config.shortcut)}</div>
      <div class="block"><b>${t.mode}</b>${seg('mode', config.mode, [['touch', t.touch], ['press', t.hard]])}</div>
      <div class="block"><b class="value"><label for="sensitivity">${t.sensitivity}</label><output id="speed" for="sensitivity">${speed()}</output></b><input type="range" id="sensitivity" min="0.2" max="2.5" step="0.1" value="${config.sensitivity}"><div class="ends"><span>${t.slow}</span><span>${t.fast}</span></div></div>
      ${check('overlay', `<b style="font-weight:600">${t.overlay}</b><br><span class="note">${t.overlayHelp}</span>`, o.show).replace('class="row"', 'class="row block"')}
      ${o.show ? `<div class="row" style="border:0;padding-bottom:12px"><span>${t.place}</span><div class="place">${places.map((p) => `<button id="place-${p}" data-set="position" data-v="${p}" aria-label="${t.place} ${p}" aria-pressed="${p === o.position}"></button>`).join('')}</div></div>
      <div class="row" style="border:0"><label for="size">${t.size}</label><input type="range" id="size" style="width:132px" min="160" max="340" step="10" value="${o.size}"></div>` : ''}
      ${check('autostart', t.autostart, config.autostart).replace('class="row"', 'class="row block"')}
      ${check('updates', `${t.updates}<br><span class="note">${t.updatesHelp}</span>`, config.auto_update).replace('class="row"', 'class="row block"')}
      <div class="row"><label for="lang">${t.lang}</label><select id="lang"><option value="uz" ${config.lang === 'uz' ? 'selected' : ''}>O'zbekcha</option><option value="en" ${config.lang === 'en' ? 'selected' : ''}>English</option></select></div>
      <div class="row"><button id="reset">${askReset ? t.sure : t.reset}</button><span class="note">${version}</span></div>`;
  }

  function notice(text, button) {
    $('notice').hidden = !text;
    $('notice').firstElementChild.textContent = text || '';
    $('allow').hidden = !button;
    $('allow').textContent = button || '';
    $('allow').disabled = false;
  }
  function showStatus() {
    if (updating === 'busy') { notice(t.update + update, t.updating); $('allow').disabled = true; }
    else if (updating) notice(t.updateFailed + SITE);
    else if (!status.permission) notice(t.noPermission, t.allow);
    else if (!status.trackpad) notice(t.noTrackpad);
    else if (update) notice(t.update + update, t.updateNow);
    else notice();
  }

  function drawZones() {
    pad = drawPad($('pad'), config.zones);
    for (const z of $('pad').querySelectorAll('.zone')) {
      z.classList.toggle('sel', z.classList.contains(picked));
      z.insertAdjacentHTML('beforeend', '<span class="grip"></span>');
    }
  }

  function render() {
    t = tr(config.lang);
    document.documentElement.lang = config.lang;
    const focus = document.activeElement?.id, top = $('panel').scrollTop;
    $('enabled').checked = config.enabled;
    $('state').textContent = config.enabled ? t.on : t.off;
    $('drag').textContent = t.drag;
    for (const n of ['zones', 'general']) {
      $(`tab-${n}`).textContent = t[n];
      $(`tab-${n}`).setAttribute('aria-selected', tab === n);
    }
    $('panel').innerHTML = tab === 'zones' ? zonesPanel() : generalPanel();
    $('panel').scrollTop = top;
    if (focus) $(focus)?.focus({ focusVisible: false });
    drawZones();
    showStatus();
  }

  // ---- input ----
  $('panel').addEventListener('click', (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.id !== 'reset') askReset = false;
    if ('rec' in b.dataset) return record(b.dataset.rec);
    if (b.dataset.pick) { picked = b.dataset.pick; if (recording) record(); return render(); }
    if (b.id === 'reset') {
      if (!askReset) { askReset = true; return render(); }
      askReset = false;
      clearTimeout(saveTimer);
      return invoke('reset_config').then((c) => { config = c; render(); });
    }
    const v = b.dataset.v;
    change(() => {
      if (b.dataset.set === 'axis') zoneOf(picked).axis = v;
      if (b.dataset.set === 'mode') config.mode = v;
      if (b.dataset.set === 'position') config.overlay.position = v;
    });
  });
  $('panel').addEventListener('change', (e) => {
    const { id, checked, value } = e.target;
    if (e.target.type === 'range') return save(true);
    if (id === 'own' && recording) record();
    change(() => {
      if (id.startsWith('on-')) { picked = id.slice(3); zoneOf(picked).enabled = checked; }
      if (id === 'invert') zoneOf(picked).invert = checked;
      if (id === 'own') zoneOf(picked).shortcut = checked ? structuredClone(config.shortcut) : null;
      if (id === 'overlay') config.overlay.show = checked;
      if (id === 'updates') config.auto_update = checked;
      if (id === 'autostart') config.autostart = checked;
      if (id === 'lang') config.lang = value;
    });
    if (id === 'own' && checked) record(picked);
  });
  $('panel').addEventListener('input', (e) => {
    if (e.target.id === 'sensitivity') { config.sensitivity = +e.target.value; $('speed').textContent = speed(); }
    else if (e.target.id === 'size') config.overlay.size = +e.target.value;
    else return;
    save();
  });
  $('enabled').addEventListener('change', (e) => change(() => { config.enabled = e.target.checked; }));
  for (const n of ['zones', 'general']) $(`tab-${n}`).addEventListener('click', () => { tab = n; askReset = false; if (recording) record(); render(); });
  $('allow').addEventListener('click', () => {
    if (!status.permission) return invoke('ask_permission');
    updating = 'busy';
    showStatus();
    invoke('install_update').catch(() => { updating = 'failed'; showStatus(); });
  });
  document.addEventListener('contextmenu', (e) => e.preventDefault());

  // Move and resize zones. Edges snap to the trackpad's edges and to other zones.
  $('pad').addEventListener('pointerdown', (e) => {
    const el = e.target.closest('.zone');
    if (!el || e.button) return;
    const z = config.zones[el.dataset.i];
    const resize = e.target.classList.contains('grip');
    if (picked !== z.action || tab !== 'zones') { picked = z.action; tab = 'zones'; if (recording) record(); render(); }
    const box = $('pad').getBoundingClientRect(), from = { ...z.rect };
    const others = config.zones.filter((o) => o !== z && o.enabled).map((o) => o.rect);
    const linesX = [0, 1, ...others.flatMap((r) => [r.x, r.x + r.w])], linesY = [0, 1, ...others.flatMap((r) => [r.y, r.y + r.h])];
    const pull = (v, lines) => lines.reduce((best, l) => (Math.abs(l - v) < Math.min(SNAP, Math.abs(best - v) || SNAP) ? l : best), v);
    const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
    const move = (m) => {
      const dx = (m.clientX - e.clientX) / box.width, dy = (m.clientY - e.clientY) / box.height, r = z.rect;
      if (resize) {
        r.w = clamp(pull(from.x + from.w + dx, linesX) - r.x, MIN, 1 - r.x);
        r.h = clamp(pull(from.y + from.h + dy, linesY) - r.y, MIN, 1 - r.y);
      } else {
        const place = (v, size, lines) => {
          const a = pull(v, lines), b = pull(v + size, lines) - size;
          return clamp(a !== v ? a : b, 0, 1 - size);
        };
        r.x = place(from.x + dx, r.w, linesX);
        r.y = place(from.y + dy, r.h, linesY);
      }
      const now = pad.zone(z.action).style;
      now.left = `${r.x * 100}%`; now.top = `${r.y * 100}%`; now.width = `${r.w * 100}%`; now.height = `${r.h * 100}%`;
    };
    const stop = () => {
      dragging = false;
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', stop);
      removeEventListener('pointercancel', stop);
      if (JSON.stringify(from) !== JSON.stringify(z.rect)) save(true);
    };
    dragging = true;
    addEventListener('pointermove', move);
    addEventListener('pointerup', stop);
    addEventListener('pointercancel', stop);
  });

  // ---- live ----
  const on = {
    armed: (e) => pad.ready(e.actions),
    disarmed: () => { pad.ready(null); pad.active(null); },
    begin: (e) => { pad.active(e.action); pad.level(e.action, e.level); },
    level: (e) => pad.level(e.action, e.level),
    end: () => pad.active(null),
    touch: (e) => pad.finger(e.contacts[0]),
    recording: (e) => { held = e.shortcut.mods.length ? e.shortcut : null; if (recording) render(); },
    recorded: (e) => {
      const who = recording;
      recording = null;
      held = null;
      if (!who) return;
      if (e.shortcut) change(() => { if (who === 'main') config.shortcut = e.shortcut; else zoneOf(who).shortcut = e.shortcut; });
      else render();
    },
    refused: () => { badKeys = recording; recording = null; held = null; render(); },
  };
  invoke('boot').then((b) => {
    ({ config, status, os, version, update } = b);
    if (zoneOf(picked) && !zoneOf(picked).enabled) picked = ORDER.find((a) => zoneOf(a).enabled) || picked;
    $('logo').innerHTML = LOGO;
    render();
    listen('update', (e) => { update = e.payload; showStatus(); });
    // The menu bar can change settings too.
    listen('config', (e) => { if (!dragging && !saveTimer && JSON.stringify(e.payload) !== JSON.stringify(config)) { config = e.payload; render(); } });
    listen('flitfy', (e) => on[e.payload.type]?.(e.payload));
    setInterval(async () => {
      const s = await invoke('status');
      if (JSON.stringify(s) === JSON.stringify(status)) return;
      status = s;
      if (!dragging) render();
    }, 1500);
  });
}
