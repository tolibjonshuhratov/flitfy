{
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  let pad, config, ready;

  const say = (text, value = '') => { $('t').textContent = text; $('v').textContent = value; };
  const percent = (v) => (v == null ? '' : `${Math.round(v * 100)}%`);
  const idle = () => say(tr(config.lang).slide);
  const draw = (c) => { config = c; pad = drawPad($('pad'), c.zones); pad.ready(ready); idle(); };

  const on = {
    armed: (e) => { ready = e.actions; pad.ready(ready); pad.active(null); idle(); },
    begin: (e) => { pad.active(e.action); pad.level(e.action, e.level); say(tr(config.lang)[e.action], e.level == null && e.action !== 'track' ? '–' : percent(e.level)); },
    level: (e) => { pad.level(e.action, e.level); say(tr(config.lang)[e.action], percent(e.level)); },
    track: (e) => say(tr(config.lang)[e.next ? 'next' : 'previous']),
    end: () => pad.active(null),
    touch: (e) => pad.finger(e.contacts[0]),
  };
  invoke('boot').then((b) => {
    draw(b.config);
    listen('config', (e) => draw(e.payload));
    listen('flitfy', (e) => on[e.payload.type]?.(e.payload));
  });
}
